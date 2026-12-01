"""Lightweight Blue-Phosphor syntax highlighter (stdlib only).

Supports Python, Rust, KiCad S-expressions, JSON/JSONC, Shell/PowerShell, TOML,
and TypeSpec.
"""

from __future__ import annotations

import html
import re

_PY_KEYWORDS = frozenset(
    {
        "False",
        "None",
        "True",
        "and",
        "as",
        "assert",
        "async",
        "await",
        "break",
        "class",
        "continue",
        "def",
        "del",
        "elif",
        "else",
        "except",
        "finally",
        "for",
        "from",
        "global",
        "if",
        "import",
        "in",
        "is",
        "lambda",
        "match",
        "case",
        "nonlocal",
        "not",
        "or",
        "pass",
        "raise",
        "return",
        "try",
        "type",
        "while",
        "with",
        "yield",
    }
)

_PY_TOKEN_RE = re.compile(
    r"(?P<cmt>#[^\n]*)"
    r'|(?P<str>(?:[rRuUbBfF]{0,2})(?:"""[\s\S]*?"""|\'\'\'[\s\S]*?\'\'\'|"(?:\\.|[^"\\\n])*"|\'(?:\\.|[^\'\\\n])*\'))'
    r"|(?P<dec>@[A-Za-z_][A-Za-z0-9_\.]*)"
    r"|(?P<num>\b(?:0[xXbBoO][0-9a-fA-F_]+|\d[\d_]*(?:\.[\d_]+)?(?:[eE][+-]?\d+)?)\b)"
    r"|(?P<id>\b[A-Za-z_][A-Za-z0-9_]*\b)"
    r"|(?P<op>[+\-*/%=<>!&|^~:;,\.\(\)\[\]\{\}]+)"
)
_PY_DIRECT_CLASSES = {
    "cmt": "tok-cmt",
    "str": "tok-str",
    "dec": "tok-dec",
    "num": "tok-num",
    "op": "tok-op",
}

_RUST_KEYWORDS = frozenset(
    {
        "as",
        "async",
        "await",
        "break",
        "const",
        "continue",
        "crate",
        "dyn",
        "else",
        "enum",
        "extern",
        "false",
        "fn",
        "for",
        "if",
        "impl",
        "in",
        "let",
        "loop",
        "match",
        "mod",
        "move",
        "mut",
        "pub",
        "ref",
        "return",
        "self",
        "Self",
        "static",
        "struct",
        "super",
        "trait",
        "true",
        "type",
        "unsafe",
        "use",
        "where",
        "while",
    }
)

_RUST_TOKEN_RE = re.compile(
    r"(?P<cmt>//[^\n]*|/\*[\s\S]*?\*/)"
    r"|(?P<dec>#!?\[[^\]]*\])"
    r'|(?P<str>r#*"[\s\S]*?"#*|"(?:\\.|[^"\\\n])*")'
    r"|(?P<lt>'[a-z_][a-z0-9_]*\b)"
    r"|(?P<mac>\b[a-z_][a-z0-9_]*!)"
    r"|(?P<num>\b(?:0[xXbBoO][0-9a-fA-F_]+|\d[\d_]*(?:\.[\d_]+)?(?:[eE][+-]?\d+)?(?:[iu](?:8|16|32|64|128|size)|f(?:32|64))?)\b)"
    r"|(?P<id>\b[A-Za-z_][A-Za-z0-9_]*\b)"
    r"|(?P<op>[+\-*/%=<>!&|^~:;,\.\(\)\[\]\{\}?]+)"
)

_SEXP_TOKEN_RE = re.compile(
    r"(?P<cmt>;[^\n]*)"
    r'|(?P<str>"(?:\\.|[^"\\\n])*")'
    r"|(?P<num>-?\b\d+(?:\.\d+)?\b)"
    r"|(?P<kw>(?<=\()[a-zA-Z_][a-zA-Z0-9_\-\.]*)"
    r"|(?P<op>[()])"
)

_JSON_TOKEN_RE = re.compile(
    r"(?P<cmt>//[^\n]*|/\*[\s\S]*?\*/)"
    r'|(?P<key>"(?:\\.|[^"\\])*"(?=\s*:))'
    r'|(?P<str>"(?:\\.|[^"\\])*")'
    r"|(?P<num>-?\b\d+(?:\.\d+)?(?:[eE][+-]?\d+)?\b)"
    r"|(?P<kw>\b(?:true|false|null)\b)"
    r"|(?P<op>[\{\}\[\]:,])"
)

_SHELL_TOKEN_RE = re.compile(
    r"(?P<cmt>#[^\n]*)"
    r'|(?P<str>"(?:\\.|[^"\\\n])*"|\'[^\'\\\n]*\')'
    r"|(?P<dec>(?:(?<=\s)|^)--?[A-Za-z0-9][A-Za-z0-9_-]*)"
    r"|(?P<var>\$\{?[A-Za-z_][A-Za-z0-9_:]*\}?)"
    r"|(?P<kw>\b(?:uv|python|pip|pytest|cargo|git|cd|mkdir|run|add|install|kcr|kicad-cruncher)\b)"
)

_TOML_TOKEN_RE = re.compile(
    r"(?P<cmt>#[^\n]*)"
    r"|(?P<cls>^\[\[?[^\]\n]+\]\]?)"
    r'|(?P<str>"(?:\\.|[^"\\\n])*"|\'[^\'\\\n]*\')'
    r"|(?P<kw>\b(?:true|false)\b)"
    r"|(?P<num>\b\d+(?:\.\d+)?\b)"
    r"|(?P<fn>^[A-Za-z0-9_.-]+(?=\s*=))",
    re.MULTILINE,
)

_TSP_TOKEN_RE = re.compile(
    r"(?P<cmt>//[^\n]*|/\*[\s\S]*?\*/)"
    r'|(?P<str>"(?:\\.|[^"\\\n])*")'
    r"|(?P<dec>@[A-Za-z_][A-Za-z0-9_\.]*)"
    r"|(?P<kw>\b(?:import|namespace|model|enum|union|scalar|alias|op|interface|extends|is|using)\b)"
    r"|(?P<cls>\b[A-Z][A-Za-z0-9_]*\b)"
    r"|(?P<num>\b\d+(?:\.\d+)?\b)"
)

_LANG_SPECS: dict[str, tuple[re.Pattern[str], dict[str, str]]] = {
    "json": (
        _JSON_TOKEN_RE,
        {
            "cmt": "tok-cmt",
            "key": "tok-cls",
            "str": "tok-str",
            "num": "tok-num",
            "kw": "tok-kw",
            "op": "tok-op",
        },
    ),
    "jsonc": (
        _JSON_TOKEN_RE,
        {
            "cmt": "tok-cmt",
            "key": "tok-cls",
            "str": "tok-str",
            "num": "tok-num",
            "kw": "tok-kw",
            "op": "tok-op",
        },
    ),
    "sexp": (
        _SEXP_TOKEN_RE,
        {
            "cmt": "tok-cmt",
            "str": "tok-str",
            "num": "tok-num",
            "kw": "tok-kw",
            "op": "tok-op",
        },
    ),
    "lisp": (
        _SEXP_TOKEN_RE,
        {
            "cmt": "tok-cmt",
            "str": "tok-str",
            "num": "tok-num",
            "kw": "tok-kw",
            "op": "tok-op",
        },
    ),
    "sh": (
        _SHELL_TOKEN_RE,
        {"cmt": "tok-cmt", "str": "tok-str", "dec": "tok-dec", "var": "tok-cls", "kw": "tok-kw"},
    ),
    "bash": (
        _SHELL_TOKEN_RE,
        {"cmt": "tok-cmt", "str": "tok-str", "dec": "tok-dec", "var": "tok-cls", "kw": "tok-kw"},
    ),
    "shell": (
        _SHELL_TOKEN_RE,
        {"cmt": "tok-cmt", "str": "tok-str", "dec": "tok-dec", "var": "tok-cls", "kw": "tok-kw"},
    ),
    "powershell": (
        _SHELL_TOKEN_RE,
        {"cmt": "tok-cmt", "str": "tok-str", "dec": "tok-dec", "var": "tok-cls", "kw": "tok-kw"},
    ),
    "ps1": (
        _SHELL_TOKEN_RE,
        {"cmt": "tok-cmt", "str": "tok-str", "dec": "tok-dec", "var": "tok-cls", "kw": "tok-kw"},
    ),
    "pwsh": (
        _SHELL_TOKEN_RE,
        {"cmt": "tok-cmt", "str": "tok-str", "dec": "tok-dec", "var": "tok-cls", "kw": "tok-kw"},
    ),
    "toml": (
        _TOML_TOKEN_RE,
        {
            "cmt": "tok-cmt",
            "cls": "tok-cls",
            "str": "tok-str",
            "kw": "tok-kw",
            "num": "tok-num",
            "fn": "tok-fn",
        },
    ),
    "tsp": (
        _TSP_TOKEN_RE,
        {
            "cmt": "tok-cmt",
            "str": "tok-str",
            "dec": "tok-dec",
            "kw": "tok-kw",
            "cls": "tok-cls",
            "num": "tok-num",
        },
    ),
    "typespec": (
        _TSP_TOKEN_RE,
        {
            "cmt": "tok-cmt",
            "str": "tok-str",
            "dec": "tok-dec",
            "kw": "tok-kw",
            "cls": "tok-cls",
            "num": "tok-num",
        },
    ),
}


def _span(cls: str, text: str) -> str:
    return f'<span class="{cls}">{html.escape(text)}</span>'


def _classify_python_ident(token: str, prev_kw: str) -> str:
    if token in _PY_KEYWORDS:
        return _span("tok-kw", token)
    if prev_kw == "def":
        return _span("tok-fn", token)
    if prev_kw == "class":
        return _span("tok-cls", token)
    if token[0].isupper() and not token.isupper():
        return _span("tok-cls", token)
    if token.isupper() and len(token) > 1:
        return _span("tok-dec", token)
    return html.escape(token)


def _highlight_python(code: str) -> str:
    out: list[str] = []
    pos = 0
    prev_kw = ""
    for match in _PY_TOKEN_RE.finditer(code):
        if match.start() > pos:
            out.append(html.escape(code[pos : match.start()]))
        pos = match.end()
        kind = match.lastgroup or ""
        token = match.group()
        if kind == "id":
            out.append(_classify_python_ident(token, prev_kw))
            prev_kw = token if token in {"def", "class"} else ""
        else:
            out.append(_span(_PY_DIRECT_CLASSES[kind], token))
            if kind != "cmt":
                prev_kw = ""
    if pos < len(code):
        out.append(html.escape(code[pos:]))
    return "".join(out)


def _highlight_rust(code: str) -> str:
    out: list[str] = []
    pos = 0
    prev_kw = ""
    direct = {
        "cmt": "tok-cmt",
        "dec": "tok-dec",
        "str": "tok-str",
        "lt": "tok-dec",
        "mac": "tok-fn",
        "num": "tok-num",
        "op": "tok-op",
    }
    for match in _RUST_TOKEN_RE.finditer(code):
        if match.start() > pos:
            out.append(html.escape(code[pos : match.start()]))
        pos = match.end()
        kind = match.lastgroup or ""
        token = match.group()
        if kind == "id":
            if token in _RUST_KEYWORDS:
                out.append(_span("tok-kw", token))
                prev_kw = token if token in {"fn", "struct", "enum", "trait", "type"} else ""
            elif prev_kw == "fn":
                out.append(_span("tok-fn", token))
                prev_kw = ""
            elif prev_kw in {"struct", "enum", "trait", "type"} or (
                token[0].isupper() and not token.isupper()
            ):
                out.append(_span("tok-cls", token))
                prev_kw = ""
            elif token.isupper() and len(token) > 1:
                out.append(_span("tok-dec", token))
                prev_kw = ""
            else:
                out.append(html.escape(token))
                prev_kw = ""
        else:
            out.append(_span(direct[kind], token))
            if kind != "cmt":
                prev_kw = ""
    if pos < len(code):
        out.append(html.escape(code[pos:]))
    return "".join(out)


def _highlight_pattern(
    code: str, pattern: re.Pattern[str], classes: dict[str, str]
) -> str:
    out: list[str] = []
    pos = 0
    for match in pattern.finditer(code):
        if match.start() > pos:
            out.append(html.escape(code[pos : match.start()]))
        pos = match.end()
        kind = match.lastgroup or ""
        out.append(_span(classes[kind], match.group()))
    if pos < len(code):
        out.append(html.escape(code[pos:]))
    return "".join(out)


def highlight_code(code: str, lang: str) -> str:
    normalized = lang.strip().lower()
    if normalized in {"py", "python", "python3"}:
        return _highlight_python(code)
    if normalized in {"rs", "rust"}:
        return _highlight_rust(code)
    spec = _LANG_SPECS.get(normalized)
    if spec is not None:
        return _highlight_pattern(code, spec[0], spec[1])
    return html.escape(code)


def render_code_block(code: str, lang: str = "", *, label: str | None = None) -> str:
    norm_lang = lang.strip().lower() or "text"
    display_label = label or norm_lang
    highlighted = highlight_code(code.rstrip("\n"), norm_lang)
    return (
        '<div class="mk-code-block">'
        '<div class="mk-code-bar">'
        f"<span>{html.escape(display_label)}</span>"
        '<button type="button" class="mk-copy-btn">Copy</button>'
        "</div>"
        f'<pre><code class="lang-{html.escape(norm_lang, quote=True)}">'
        f"{highlighted}</code></pre>"
        "</div>"
    )
