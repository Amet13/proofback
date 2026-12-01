#!/usr/bin/env python3
"""Check the release files that other projects depend on, before they are published.

Usage: check-release-files.py <dir> <version>

The contract (docs/releasing.md):
- `proofback-node.tgz` is published with every release. overfull pins it by URL
  (`releases/download/vX.Y.Z/proofback-node.tgz`) and calls `load()` and `locate()`.
- That Node API (`load()`, `locate(pdf, { synctex, sources, queries })` with the
  locate-v1 shapes) changes only with a major version.
- `proofback-vscode.vsix` is published with every release (stable "latest" link).
"""
import json
import sys
import tarfile
from pathlib import Path

ENGINE = ("package/engine/proofback_wasm.js", "package/engine/proofback_wasm_bg.wasm")


def check_node(path: Path, version: str) -> list[str]:
    errors = []
    try:
        with tarfile.open(path, "r:gz") as tar:
            names = set(tar.getnames())

            def text(name: str) -> str:
                member = tar.extractfile(name)
                return member.read().decode("utf-8") if member else ""

            pkg = json.loads(text("package/package.json")) if "package/package.json" in names else {}
            if pkg.get("name") != "proofback":
                errors.append(f"{path.name}: package name is {pkg.get('name')!r}, not 'proofback'")
            if pkg.get("version") != version:
                errors.append(f"{path.name}: package version is {pkg.get('version')!r}, not {version!r}")
            for need in ("package/lib/index.js", "package/lib/index.d.ts", *ENGINE):
                if need not in names:
                    errors.append(f"{path.name}: missing {need}")
            if "package/lib/index.js" in names:
                js = text("package/lib/index.js")
                exports = js[js.rfind("module.exports"):]
                for fn in ("load", "locate"):
                    if fn not in exports.split("{", 1)[-1].split("}", 1)[0].replace(" ", "").split(","):
                        errors.append(f"{path.name}: lib/index.js does not export {fn}()")
            if "package/lib/index.d.ts" in names:
                dts = text("package/lib/index.d.ts")
                for decl in ("export function load(", "export function locate(", "interface LocateQuery", "interface LocateResult"):
                    if decl not in dts:
                        errors.append(f"{path.name}: lib/index.d.ts has no `{decl}`")
    except (OSError, tarfile.TarError, json.JSONDecodeError) as e:
        errors.append(f"{path.name}: not a readable package ({e})")
    return errors


def main() -> int:
    if len(sys.argv) != 3:
        print(__doc__.strip().splitlines()[2], file=sys.stderr)
        return 2
    folder, version = Path(sys.argv[1]), sys.argv[2].lstrip("v")
    errors = []
    for required in ("proofback-node.tgz", "proofback-vscode.vsix"):
        if not (folder / required).is_file():
            errors.append(f"missing release file {required} (a contract, see docs/releasing.md)")
    if (folder / "proofback-node.tgz").is_file():
        errors += check_node(folder / "proofback-node.tgz", version)
    for e in errors:
        print(f"::error::{e}")
    if errors:
        return 1
    print(f"release files for {version}: proofback-node.tgz and proofback-vscode.vsix present; Node API has load() and locate()")
    return 0


if __name__ == "__main__":
    sys.exit(main())
