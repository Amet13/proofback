# proofback for VS Code

Shows reviewer feedback imported with [proofback](https://github.com/Amet13/proofback)
on the exact lines of your LaTeX sources.

- **Review feedback** view in the Explorer, grouped by file.
- Highlights on the anchored text, with the reviewer's note on hover.
- Mark items done, won't fix or discuss; reply; apply suggested edits after
  previewing the diff.

## Install

From the VS Code Marketplace or Open VSX, search for **proofback** (once published), or install `proofback-vscode.vsix` from the
[latest release](https://github.com/Amet13/proofback/releases/latest): in VS Code, run
**Extensions: Install from VSIX…**, or `code --install-extension proofback-vscode.vsix`.

Requires the `proofback` command (set `proofback.path` if it is not on your PATH)
and a project initialised with `proofback init`.

## Settings

- `proofback.path`: path to the `proofback` executable (default `proofback`).
- `proofback.showResolved`: also show items that are done, won't fix or duplicates.

## Feedback

Bugs and ideas: [github.com/Amet13/proofback/issues](https://github.com/Amet13/proofback/issues).
