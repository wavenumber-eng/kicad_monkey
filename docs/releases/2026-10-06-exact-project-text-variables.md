# Exact acquired project text variables

`KiCadProject.exact_source_text_variables()` is an opt-in public Source read of
the already acquired raw project snapshot. It returns immutable, encounter-
ordered string pairs without trimming names, merging case, expanding references
or coercing values. Missing variables return an empty tuple. A present container
must be an object, names must be nonempty strings, and values must be strings;
empty values and whitespace-containing names are retained.

The method performs no file discovery and leaves existing project constructors,
coercive getters/setters and typed views unchanged. New PCB host finalization uses
it to carry exact project parameters into the existing Design composer. Source
tests cover strict refusal and immutable snapshots; real Python/native PCB
Cruncher tests exercise the same acquired context before output.

The package calendar version remains `2026.10.6`.
