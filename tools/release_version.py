"""Read or set FasterHenry's workspace version and internal path requirements."""

import argparse
import re
import subprocess
from pathlib import Path

try:
    import tomllib
except ImportError:
    import tomli as tomllib


# The CLI inherits the root library requirement. WASM depends on the CLI directly.
VERSION_TABLES = {
    Path("Cargo.toml"): [("workspace", "package"), ("workspace", "dependencies", "fasterhenry")],
    Path("fasterhenry-wasm/Cargo.toml"): [("dependencies", "fasterhenry-cli")],
}


def set_version(text, keys, new):
    document = tomllib.loads(text)
    table = document
    for key in keys:
        table = table[key]
    old = table["version"]
    if old == new:
        return text
    table["version"] = new

    # Keep comments and formatting. Accept a literal replacement only when the
    # parsed document changes at exactly the requested key.
    literal = rf"""(["'])({re.escape(old)})\1"""
    for match in re.finditer(literal, text):
        start, end = match.span(2)
        candidate = text[:start] + new + text[end:]
        if tomllib.loads(candidate) == document:
            return candidate
    raise ValueError(f"Could not edit {'.'.join((*keys, 'version'))}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("version", nargs="?")
    new = parser.parse_args().version
    if new is None:
        with Path("Cargo.toml").open("rb") as manifest:
            print(tomllib.load(manifest)["workspace"]["package"]["version"])
        return
    if not re.fullmatch(r"[0-9A-Za-z.+-]+", new):
        parser.error("expected a Cargo release version")

    originals = {path: path.read_bytes() for path in VERSION_TABLES}
    edits = {}
    for path, tables in VERSION_TABLES.items():
        text = originals[path].decode("utf-8")
        for keys in tables:
            text = set_version(text, keys, new)
        edits[path] = text.encode("utf-8")

    # Cargo validates the target and resolves all three crates before this bump
    # succeeds. Restore the release inputs on error so the command can be retried.
    lockfile = Path("Cargo.lock")
    originals[lockfile] = lockfile.read_bytes()
    try:
        for path, content in edits.items():
            if content != originals[path]:
                path.write_bytes(content)
        subprocess.run(["cargo", "update", "--workspace"], check=True)
    except (OSError, subprocess.CalledProcessError, KeyboardInterrupt):
        for path, original in originals.items():
            if not path.exists() or path.read_bytes() != original:
                path.write_bytes(original)
        raise


if __name__ == "__main__":
    main()
