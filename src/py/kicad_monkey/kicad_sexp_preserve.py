"""Internal claim-on-parse S-expression preservation helpers.

Guarantees that unrecognized child S-expressions (lists and bare atoms)
survive ``from_sexp()`` -> ``to_sexp()`` round-trips without ghost-resurrecting
typed fields that a caller deliberately cleared, and without aliasing or
mutating ``_raw_sexp``.

This module is strictly internal (not part of ``PUBLIC_API_EXPORTS``).
"""

from __future__ import annotations

from typing import Any, Callable, Mapping, Optional, Sequence

from .kicad_sexpr import QuotedString


def _is_bare_atom(elem: Any) -> bool:
    """Return True iff *elem* is an unquoted bare string atom (not QuotedString)."""
    return type(elem) is str


def _is_tagged_list(elem: Any, tag: str) -> bool:
    """Return True iff *elem* is a non-empty list whose head is bare string *tag*."""
    return isinstance(elem, list) and len(elem) > 0 and type(elem[0]) is str and elem[0] == tag


def preserve_uuid(raw: Any) -> Optional[str]:
    """Convert a parsed ``(uuid ...)`` value to ``Optional[str]``.

    Unlike ``unquote_string(get_value(sexp, 'uuid'))`` (which collapses absent
    ``None`` and present ``(uuid "")`` both into ``""``), this returns ``None``
    when absent and ``""`` when explicitly present as an empty string.
    """
    if raw is None:
        return None
    if isinstance(raw, QuotedString):
        return str(raw)
    if isinstance(raw, str):
        if len(raw) >= 2 and raw[0] == '"' and raw[-1] == '"':
            return raw[1:-1]
        return raw
    return str(raw)


def parse_uuid_field(raw: Any) -> tuple[str, bool]:
    """Parse an optional ``(uuid ...)`` value while keeping ``uuid == ""`` back-compat.

    Returns ``(uuid_value, has_empty_uuid)``:
    - Absent ``(uuid ...)`` (``raw is None``) -> ``("", False)``
    - Explicit ``(uuid "")`` -> ``("", True)``
    - Non-empty ``(uuid "abc")`` -> ``("abc", False)``
    """
    val = preserve_uuid(raw)
    if val is None:
        return "", False
    if val == "":
        return "", True
    return val, False


def _clone_item(elem: Any) -> Any:
    """Iteratively deep-copy a parsed S-expression list without recursion limits.

    Scalars (str, QuotedString, int, float, bool, None) are immutable so only
    nested ``list`` containers need copying to avoid aliasing with ``_raw_sexp``.
    """
    if not isinstance(elem, list):
        return elem
    root: list[Any] = []
    stack: list[tuple[list[Any], list[Any]]] = [(elem, root)]
    while stack:
        src, dst = stack.pop()
        for child in src:
            if isinstance(child, list):
                child_copy: list[Any] = []
                dst.append(child_copy)
                stack.append((child, child_copy))
            else:
                dst.append(child)
    return root


class SexpReader:
    """Claim-on-parse wrapper over a parsed KiCad S-expression list.

    Tracks claimed child indices from ``start_index`` onward using an ``int``
    bitmask for small nodes (<= 64 elements) and a ``bytearray`` for larger
    nodes.  Any child not claimed during ``from_sexp()`` is returned by
    :meth:`remaining` in original source order.
    """

    __slots__ = ("_sexp", "_start", "_len", "_use_mask", "_mask", "_full_mask", "_flags")

    def __init__(self, sexp: list, *, start_index: int = 1) -> None:
        self._sexp = sexp
        n = len(sexp)
        start = start_index if start_index >= 0 else 0
        if start > n:
            start = n
        self._start = start
        self._len = n
        span = n - start
        if span <= 64:
            self._use_mask = True
            self._mask = 0
            self._full_mask = (1 << span) - 1 if span > 0 else 0
            self._flags: Optional[bytearray] = None
        else:
            self._use_mask = False
            self._mask = 0
            self._full_mask = 0
            self._flags = bytearray(span)

    @property
    def sexp(self) -> list:
        return self._sexp

    def _is_claimed_rel(self, rel: int) -> bool:
        if self._use_mask:
            return bool(self._mask & (1 << rel))
        assert self._flags is not None
        return bool(self._flags[rel])

    def _claim_rel(self, rel: int) -> None:
        if self._use_mask:
            self._mask |= 1 << rel
        else:
            assert self._flags is not None
            self._flags[rel] = 1

    def claim(self, index: int) -> None:
        """Mark absolute child *index* as claimed."""
        if self._start <= index < self._len:
            self._claim_rel(index - self._start)

    def is_claimed(self, index: int) -> bool:
        """Return True if absolute child *index* has been claimed (or precedes start)."""
        if index < self._start:
            return True
        if index >= self._len:
            return False
        return self._is_claimed_rel(index - self._start)

    def take(self, tag: str) -> Optional[list]:
        """Claim and return the first unclaimed sublist headed by *tag*."""
        sexp = self._sexp
        start = self._start
        for idx in range(start, self._len):
            rel = idx - start
            if self._is_claimed_rel(rel):
                continue
            elem = sexp[idx]
            if _is_tagged_list(elem, tag):
                self._claim_rel(rel)
                return elem
        return None

    def take_all(self, tag: str) -> list[list]:
        """Claim and return all unclaimed sublists headed by *tag* in source order."""
        found: list[list] = []
        sexp = self._sexp
        start = self._start
        for idx in range(start, self._len):
            rel = idx - start
            if self._is_claimed_rel(rel):
                continue
            elem = sexp[idx]
            if _is_tagged_list(elem, tag):
                self._claim_rel(rel)
                found.append(elem)
        return found

    def take_last(self, tag: str) -> Optional[list]:
        """Claim ALL unclaimed sublists headed by *tag* and return the last (or None).

        Matches KiCad C++ last-wins parsing without letting earlier duplicate
        occurrences leak into :meth:`remaining`.
        """
        last: Optional[list] = None
        sexp = self._sexp
        start = self._start
        for idx in range(start, self._len):
            rel = idx - start
            if self._is_claimed_rel(rel):
                continue
            elem = sexp[idx]
            if _is_tagged_list(elem, tag):
                self._claim_rel(rel)
                last = elem
        return last

    def take_value(self, tag: str, default: Any = None) -> Any:
        """Claim all sublists headed by *tag* and return the last value ``elem[1]``."""
        elem = self.take_last(tag)
        if elem is not None and len(elem) > 1:
            return elem[1]
        return default

    def take_first_value(self, tag: str, default: Any = None) -> Any:
        """Claim the first unclaimed sublist headed by *tag* and return ``elem[1]``."""
        elem = self.take(tag)
        if elem is not None and len(elem) > 1:
            return elem[1]
        return default

    def take_reader(self, tag: str, *, start_index: int = 1) -> Optional[SexpReader]:
        """Claim the last sublist headed by *tag* and wrap it in a child SexpReader."""
        elem = self.take_last(tag)
        if elem is None:
            return None
        return SexpReader(elem, start_index=start_index)

    def take_bare_atom(self, atom: str) -> bool:
        """Claim all unclaimed bare atoms equal to *atom* (never matching QuotedString)."""
        found = False
        sexp = self._sexp
        start = self._start
        for idx in range(start, self._len):
            rel = idx - start
            if self._is_claimed_rel(rel):
                continue
            elem = sexp[idx]
            if _is_bare_atom(elem) and elem == atom:
                self._claim_rel(rel)
                found = True
        return found

    def take_flag(self, name: str) -> tuple[bool, Optional[bool], Optional[str]]:
        """Claim bare atom ``name`` or ``[name, 'yes'|'no']`` elements.

        Returns ``(present, value, style)`` where:
        - ``present`` is True if at least one matching element was claimed.
        - ``value`` is ``True`` for bare ``name`` or ``(name yes)``, ``False`` for ``(name no)``.
        - ``style`` is ``'bare'`` or ``'list'`` reflecting the last occurrence.
        """
        present = False
        value: Optional[bool] = None
        style: Optional[str] = None
        sexp = self._sexp
        start = self._start
        for idx in range(start, self._len):
            rel = idx - start
            if self._is_claimed_rel(rel):
                continue
            elem = sexp[idx]
            if _is_bare_atom(elem) and elem == name:
                self._claim_rel(rel)
                present = True
                value = True
                style = "bare"
            elif _is_tagged_list(elem, name):
                if len(elem) == 1:
                    self._claim_rel(rel)
                    present = True
                    value = True
                    style = "empty_list"
                elif len(elem) == 2 and _is_bare_atom(elem[1]) and elem[1] in ("yes", "no"):
                    self._claim_rel(rel)
                    present = True
                    value = elem[1] == "yes"
                    style = "list"
        return present, value, style

    def take_predicate(self, predicate: Callable[[int, Any], bool]) -> list[Any]:
        """Claim and return all unclaimed items for which ``predicate(index, elem)`` is True."""
        matched: list[Any] = []
        sexp = self._sexp
        start = self._start
        for idx in range(start, self._len):
            rel = idx - start
            if self._is_claimed_rel(rel):
                continue
            elem = sexp[idx]
            if predicate(idx, elem):
                self._claim_rel(rel)
                matched.append(elem)
        return matched

    def remaining(self) -> list[Any]:
        """Return unclaimed items in source order (deep-copying lists to protect ``_raw_sexp``)."""
        if self._use_mask and self._mask == self._full_mask:
            return []
        out: list[Any] = []
        sexp = self._sexp
        start = self._start
        for idx in range(start, self._len):
            if not self._is_claimed_rel(idx - start):
                out.append(_clone_item(sexp[idx]))
        return out

    def remaining_tuple(self) -> tuple[Any, ...]:
        """Return unclaimed items as a tuple (for ``@dataclass(frozen=True)`` models)."""
        rem = self.remaining()
        return tuple(rem) if rem else ()


def append_unclaimed(result: list, unclaimed: Sequence[Any]) -> None:
    """Append preserved unclaimed S-expression items to *result* without aliasing."""
    if not unclaimed:
        return
    for elem in unclaimed:
        result.append(_clone_item(elem))


def _unquote_custom_prop(val: Any) -> str:
    if isinstance(val, QuotedString):
        return str(val)
    if isinstance(val, str):
        if len(val) >= 2 and val[0] == '"' and val[-1] == '"':
            return val[1:-1]
        return val
    return str(val)


def parse_custom_properties(elems: Sequence[Any]) -> dict[str, str]:
    """Parse repeated ``(custom_property "Key" "Value")`` S-expression lists."""
    props: dict[str, str] = {}
    for elem in elems:
        if isinstance(elem, list) and len(elem) >= 3:
            key = _unquote_custom_prop(elem[1])
            value = _unquote_custom_prop(elem[2])
            props[key] = value
    return props


def take_custom_properties(reader: SexpReader) -> dict[str, str]:
    """Claim all ``(custom_property "Key" "Value")`` children from *reader*."""
    return parse_custom_properties(reader.take_all("custom_property"))


def append_custom_properties(
    result: list, custom_properties: Mapping[str, str]
) -> None:
    """Append ``(custom_property "Key" "Value")`` forms in lexicographic key order."""
    if not custom_properties:
        return
    for key in sorted(custom_properties):
        result.append(
            [
                "custom_property",
                QuotedString(str(key)),
                QuotedString(str(custom_properties[key])),
            ]
        )
