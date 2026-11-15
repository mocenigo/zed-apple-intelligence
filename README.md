# Apple Intelligence Writing Tools for Zed

Proofread, rewrite, and summarize text in Zed with Apple's on-device model (FoundationModels, macOS 26+, Apple Silicon, Apple Intelligence enabled).

## How it works

Zed extensions run as sandboxed WASM, so they can't call Apple APIs or draw Apple's Writing Tools popover. This extension has two parts:

- `src/lib.rs`: the Zed extension. It registers and launches a language server.
- `server/`: a native Rust language server. A small Swift bridge (`server/src/bridge.swift`, compiled by `build.rs`) calls `LanguageModelSession`, because FoundationModels has only a Swift API.

The Writing Tools entries are code actions. Select text, or put the cursor in a paragraph, then click the lightning bolt at the start of the line or press `ctrl-alt-a` (see Keybinding below):

Proofread · Rewrite · Make Friendly · Make Professional · Make Concise · Summary · Key Points · Make List · Make Table

Rewrites replace the text. Summary and Key Points are inserted after it. Zed's status bar shows progress, and the change can be undone with `cmd-z`.

Enabled for: Plain Text, Markdown, LaTeX, AsciiDoc, Git Commit, HTML, reStructuredText, Typst, Org.

## Install (development)

```sh
./install-dev.sh   # builds both parts, copies them into ~/Library/Application Support/Zed/extensions
```

Then restart Zed. To use Zed's own dev-extension flow instead, run "zed: install dev extension" on this directory and put `server/target/release/apple-intelligence-lsp` on your `PATH`. You can also point to the binary in settings:

```json
{ "lsp": { "apple-intelligence": { "binary": { "path": "/path/to/apple-intelligence-lsp" } } } }
```

### Keybinding

Extensions can't ship keybindings. Run "zed: open keymap file" and add this to `~/.config/zed/keymap.json`:

```json
[
  {
    "context": "Editor",
    "bindings": { "ctrl-alt-a": "editor::ToggleCodeActions" }
  }
]
```

You can also record it in "zed: open keymap" by searching for `editor: toggle code actions`. It opens the full code-action menu, and the entries from this extension start with "Apple Intelligence:".

## Limitations

- The text goes to the model as-is, with instructions to keep markup (LaTeX, Markdown) unchanged. The model usually does this, but not always: "Make Concise" may drop `\emph{}`. Check the result and undo if needed.
- The on-device model has a small context window (about 4k tokens). Long selections fail with an error message, so select a few paragraphs at a time.
- There is no "Describe your change" entry, because code actions can't ask for free-text input.
