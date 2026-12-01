"""
KiCad Schematic Title Block

Title block and paper size definitions for schematic documents.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, Dict, List, Optional

from .kicad_sexpr import QuotedString, SexpList
from .kicad_sexp_preserve import SexpReader, append_unclaimed
from .kicad_base import unquote_string


@dataclass
class TitleBlock:
    """Schematic title block (appears in schematic border)."""
    title: str = ""
    date: str = ""
    rev: str = ""
    company: str = ""
    comments: Dict[int, str] = field(default_factory=dict)  # 1-9

    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'TitleBlock':
        """Parse from (title_block (title "...") (date "...") ...)."""
        reader = SexpReader(sexp, start_index=1)
        title = unquote_string(reader.take_value('title', ''))
        date = unquote_string(reader.take_value('date', ''))
        rev = unquote_string(reader.take_value('rev', ''))
        company = unquote_string(reader.take_value('company', ''))

        comments = {}
        for comment_elem in reader.take_all('comment'):
            if len(comment_elem) >= 3:
                num = int(comment_elem[1])
                text = unquote_string(comment_elem[2])
                comments[num] = text

        return cls(
            title=title, date=date, rev=rev, company=company,
            comments=comments,
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp,
        )

    def to_sexp(self) -> list:
        """Serialize to S-expression list."""
        result: SexpList = ['title_block']

        if self.title:
            result.append(['title', QuotedString(self.title)])
        if self.date:
            result.append(['date', QuotedString(self.date)])
        if self.rev:
            result.append(['rev', QuotedString(self.rev)])
        if self.company:
            result.append(['company', QuotedString(self.company)])

        for num in sorted(self.comments.keys()):
            result.append(['comment', num, QuotedString(self.comments[num])])

        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass
class PaperSize:
    """Paper/page size settings."""
    size: str = "A4"
    width: Optional[float] = None  # Custom width (if size == "User")
    height: Optional[float] = None  # Custom height
    portrait: bool = False
    _extra_tokens: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'PaperSize':
        """Parse from (paper "A4") or (paper "User" W H) format."""
        if not sexp or len(sexp) < 2:
            return cls()

        size = unquote_string(sexp[1])
        width = None
        height = None
        portrait = False

        idx = 2
        if len(sexp) > 2 and isinstance(sexp[2], (int, float)):
            width = float(sexp[2])
            idx = 3
        if len(sexp) > 3 and isinstance(sexp[3], (int, float)):
            height = float(sexp[3])
            idx = 4

        extra: List[Any] = []
        for tok in sexp[idx:]:
            if tok == 'portrait':
                portrait = True
            else:
                extra.append(tok)

        return cls(size=size, width=width, height=height, portrait=portrait, _extra_tokens=extra)

    def to_sexp(self) -> list:
        """Serialize to S-expression list."""
        result = ['paper', QuotedString(self.size)]
        if self.width is not None:
            result.append(self.width)
        if self.height is not None:
            result.append(self.height)
        if self.portrait:
            result.append('portrait')
        append_unclaimed(result, self._extra_tokens)
        return result
