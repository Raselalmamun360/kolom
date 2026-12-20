# M5 self-hosted sema dump

The self-hosted sema driver prints machine-comparable diagnostics by default.

## Invocation

```text
kolom চালাও selfhost/compiler/main_সিমা.ক <file>
kolom চালাও selfhost/compiler/main_সিমা.ক --summary <file>
```

Native invocation uses the executable produced for `main_সিমা.ক`:

```text
<main_সিমা_exe> [--summary] <file>
```

## Records

Each diagnostic is one tab-separated line:

```text
ERR\tlex|parse|sema\tline\tcolumn\tmessage
```

- `line` and `column` are ASCII decimal values.
- Fields do not contain unescaped tabs or line breaks.
- Records retain checker order.
- Clean input produces no stdout by default.
- `--summary` additionally prints `OK\t<program summary>` for clean input.

The Rust oracle is `kolom sema --stable <file>`. P1 parity compares exact stdout
from that command with the native self-hosted sema driver.
