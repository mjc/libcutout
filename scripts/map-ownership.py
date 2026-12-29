#!/usr/bin/env python3
"""Index tracked app source with ast-grep. Run python3 scripts/map-ownership.py at the repo root.

Requires Python 3, Git, ast-grep and sem. Open target/ownership/index.html
or query target/ownership/inventory.json. The report lists declarations and candidate writers. An assignment can shadow
a field. FFI links use exported names and cannot resolve receiver types.
Use sem find NAME --callers and the cited source to verify a decision.
"""

import argparse
import collections
import json
from pathlib import Path
import re
import subprocess

ROOTS = {
    "swift/CutoutMobile/Apps/CutoutApp/": "iOS",
    "swift/CutoutMobile/Sources/": "Swift library",
    "swift/CutoutMobile/Apps/": "Apple extensions",
    "android/src/main/": "Android",
    "android/wear/src/main/": "Wear OS",
    "garmin/source/": "Garmin",
}

RULES = {
    "Swift": {
        "type": "class_declaration",
        "field": "class_body > property_declaration",
        "computed": "class_body > property_declaration > computed_property",
        "method": "function_declaration,init_declaration",
        "write": "assignment,infix_expression",
        "call": "call_expression",
    },
    "Kotlin": {
        "type": "class_declaration,object_declaration",
        "field": "class_body > property_declaration,class_parameter",
        "method": "function_declaration",
        "write": "assignment,prefix_expression,postfix_expression",
        "call": "call_expression",
    },
    "Java": {
        "type": "class_declaration",
        "field": "field_declaration",
        "method": "method_declaration",
        "write": "assignment_expression",
        "call": "method_invocation",
    },
    "Rust": {
        "type": "struct_item,impl_item,enum_item",
        "field": "field_declaration",
        "method": "function_item",
        "write": "assignment_expression,compound_assignment_expr",
        "test": "mod_item",
    },
}
LANG = {".rs": "Rust", ".kt": "Kotlin", ".swift": "Swift", ".java": "Java"}
STORAGE = re.compile(
    r"\b(UserDefaults|SharedPreferences|getSharedPreferences|Keychain|SecItem\w+|"
    r"Application\.Storage|RustPersistenceStore|FileManager|withDatabase|"
    r"rusqlite|sqlx|SQLiteDatabase|sqlite3_\w+|CREATE TABLE(?: IF NOT EXISTS)? \w+|"
    r"INSERT (?:OR REPLACE )?INTO \w+|DELETE FROM \w+|UPDATE \w+ SET|FROM \w+)\b"
)
TYPE = re.compile(r"\b(?:class|object|struct|enum|actor|extension|impl(?:<[^>]*>)?)\s+([\w.]+)")
FIELD = re.compile(r"\b(var|let|val)\s+\x60?(\w+)")
METHOD = re.compile(r"\b(?:func|fun|fn)\s+(?:<[^>]*>\s*)?(?:[\w.]+\.)?\x60?(\w+)")
WRITE = re.compile(r"(?:(?:self|this)\??\.)?(\w+)\s*(?:[&+*/|%-]*=(?!=)|\+\+|--)")
RISK = re.compile(
    r"generation|epoch|revision|pending|retry|cursor|inflight|deadline|"
    r"lastsaved|lastsync|lastpersist|recover|restore|suppressed|phase|cache|stale|expires",
    re.I,
)


def command(*args):
    return subprocess.check_output(args, text=True).strip()


def inputs():
    result = {}
    for name in command("git", "ls-files", "-z", "--", "swift", "android", "garmin", "crates").split("\0"):
        path = Path(name)
        if not path.is_file() or path.suffix not in {*LANG, ".mc", ".sql"}:
            continue
        if re.search(r"(?:UITest|ScreenshotFixture|/tests?/|(?:/|_)tests?\.rs$)", name):
            continue
        if name.startswith("crates/") and ("/src/" in name or "/migrations/" in name):
            layer = path.parts[1]
        else:
            layer = next((v for k, v in ROOTS.items() if name.startswith(k)), None)
        if layer:
            result[name] = dict(layer=layer, fields=[], storage=[], mutations=[], calls=[], exports=[])
    return result


def syntax(language, paths):
    rules = "\n---\n".join(
        json.dumps(dict(id=key, language=language, rule=dict(kind=kind), severity="hint", message=key))
        for key, kind in RULES[language].items()
    )
    # Keep memory bounded even for large Rust modules and generated-looking source.
    for start in range(0, len(paths), 20):
        args = ["ast-grep", "scan", "-j", "2", "--json=stream", "--inline-rules", rules,
                *paths[start:start + 20]]
        records = collections.defaultdict(list)
        with subprocess.Popen(args, stdout=subprocess.PIPE) as proc:
            for raw in proc.stdout:
                node = json.loads(raw)
                bounds = node["range"]
                records[node["file"]].append((
                    bounds["byteOffset"]["start"], -bounds["byteOffset"]["end"],
                    node["ruleId"], bounds["start"]["line"] + 1, node["text"],
                ))
            if proc.wait():
                raise SystemExit(f"ast-grep failed for {language}")
        for path in paths[start:start + 20]:
            yield path, sorted(records[path])


def field_info(language, text, computed):
    if language == "Rust":
        match = re.search(r"(?:^|\s)(\w+)\s*:", text)
        return (match[1], "Rust field") if match else None
    if language == "Java":
        match = re.search(r"(\w+)\s*(?:=|;)", text)
        return (match[1], "Java field") if match else None
    match = FIELD.search(text)
    if not match:
        return None
    binding, name = match.groups()
    if computed or (language == "Kotlin" and re.search(r"\bget\s*\(\s*\)", text.split("=")[0])):
        kind = "Computed"
    elif re.search(r"@(State|Binding|FocusState|GestureState)\b", text):
        kind = "View binding"
    elif re.search(r"\b(?:Task|Job|Timer|DispatchWorkItem|Handler|Runnable|BluetoothGatt|CBPeripheral)\b", text):
        kind = "Effect handle"
    elif binding != "var":
        kind = "Fixed binding"
    elif RISK.search(name):
        kind = "Review ordering"
    else:
        kind = "Mutable"
    return name, kind


def collect(path, nodes, entry, exports):
    lang = LANG.get(Path(path).suffix)
    lines = Path(path).read_text().splitlines()
    computed = {start for start, _, kind, _, _ in nodes if kind == "computed"}
    stack = []
    fields = {}
    writes = []
    seen_calls = set()
    owner = "module"
    skipped = set()
    for start, neg_end, kind, line, text in nodes:
        while stack and start >= stack[-1][0]:
            stack.pop()
        end = -neg_end
        if stack and stack[-1][1] == "skip":
            continue
        owner, method, exported = stack[-1][1:] if stack else ("module", "", False)
        if kind in ("type", "method", "test"):
            prefix = "\n".join(lines[max(0, line - 8):line - 1])
            attrs = re.split(r"[;}]", prefix)[-1]
            if lang == "Rust" and (re.search(r"#\[(?:cfg\(test\)|(?:tokio::)?test)\]", attrs)
                                  or re.match(r"mod tests?\b", text)):
                stack.append((end, "skip", "", False))
                skipped.update(range(line, line + text.count("\n") + 1))
                continue
            if kind == "test":
                continue
            if kind == "type":
                match = TYPE.search(text.split("{", 1)[0])
                owner = match[1] if match else "module"
                stack.append((end, owner, "", "uniffi::export" in attrs))
                continue
            header = text.split("{", 1)[0]
            match = METHOD.search(header)
            method = match[1] if match else "init"
            if lang == "Java":
                method = header.split("(")[0].split()[-1]
            stack.append((end, owner, method, exported))
            if lang == "Rust" and re.search(r"&\s*mut self\b", header):
                entry["mutations"].append([owner, method, line])
            if (entry["layer"] == "cutout-mobile-ffi" and "pub " in header
                    and (exported or "uniffi::export" in attrs)):
                entry["exports"].append([owner, method, line])
                exports[method.replace("_", "").lower()].append([path, line, owner, method])
        elif kind == "field":
            info = field_info(lang, text, any(start < x < end for x in computed))
            if info:
                name, category = info
                row = dict(owner=owner, name=name, line=line, kind=category, writers=[])
                entry["fields"].append(row)
                fields[owner, name] = row
        elif kind == "write":
            if text.startswith(("++", "--")):
                text = text[2:].strip() + text[:2]
            if match := WRITE.match(text):
                writes.append((owner, match[1], method, line))
        elif kind == "call":
            # Ignore chained calls already covered by their inner AST nodes.
            head = re.split(r"[({]", text, maxsplit=1)[0].rstrip()
            match = re.search(r"\b(\w+)$", head)
            if match and any(c.isupper() for c in match[1][1:]):
                targets = exports.get(match[1].lower())
                call_line = line + head.count("\n")
                if targets and (call_line, match[1]) not in seen_calls:
                    seen_calls.add((call_line, match[1]))
                    entry["calls"].append([owner, method, call_line, match[1], targets])
    for owner, name, method, line in writes:
        if (owner, name) in fields:
            fields[owner, name]["writers"].append([method, line])
    entry["excluded"] = skipped
    for line, content in enumerate(lines, 1):
        if line in skipped or content.lstrip().startswith(("//", "*", "--")):
            continue
        if path.endswith(".mc"):
            if content.startswith("class "):
                owner = content.split()[1]
            if match := re.match(r"^    var (\w+)", content):
                entry["fields"].append(dict(owner=owner, name=match[1], line=line,
                                            kind="Garmin field", writers=[]))
        for mark in STORAGE.finditer(content):
            entry["storage"].append([line, mark[0]])


def inventory():
    files = inputs()
    exports = collections.defaultdict(list)
    for lang in ("Rust", "Swift", "Kotlin", "Java"):
        paths = [p for p in files if LANG.get(Path(p).suffix) == lang]
        for path, nodes in syntax(lang, paths):
            collect(path, nodes, files[path], exports)
    for path in files:
        if Path(path).suffix not in LANG:
            collect(path, [], files[path], exports)
    return files


def add_calls(files, graph):
    """Keep same-language function edges in scope. Cross-language hints use UniFFI only."""
    functions = {}
    for node in graph["entities"]:
        path = node["filePath"]
        if (path in files and node["entityType"] in ("function", "method", "init")
                and node["startLine"] not in files[path]["excluded"]):
            functions[node["id"]] = (path, node["name"], node["startLine"])
    links = collections.defaultdict(set)
    for edge in graph["edges"]:
        source = functions.get(edge["fromEntity"])
        target = functions.get(edge["toEntity"])
        if not source or not target or edge["refType"] != "calls":
            continue
        if source[0].rsplit(".", 1)[-1] != target[0].rsplit(".", 1)[-1]:
            continue
        links[source[0]].add((*source[1:], *target))
    for path, entry in files.items():
        del entry["excluded"]
        entry["edges"] = sorted(links[path])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=Path("target/ownership"))
    parser.add_argument("--graph", type=Path, help="Reuse sem graph JSON from this source revision")
    args = parser.parse_args()
    files = inventory()
    graph = args.graph.read_text() if args.graph else command(
        "sem", "graph", "--json", "--file-exts", ".rs", ".swift", ".kt", ".java"
    )
    add_calls(files, json.loads(graph))
    args.out.mkdir(parents=True, exist_ok=True)
    commit = command("git", "rev-parse", "--short", "HEAD")
    if command("git", "status", "--porcelain", "--", "swift", "android", "crates", "garmin"):
        commit += " + local edits"
    report = dict(commit=commit, files=files)
    (args.out / "inventory.json").write_text(json.dumps(report, indent=2) + "\n")
    template = Path(__file__).with_name("ownership-report.html").read_text()
    data = json.dumps(report, separators=(",", ":")).replace("<", r"\u003c")
    (args.out / "index.html").write_text(template.replace("__INVENTORY__", data))
    print(f"{len(files)} files in {args.out}")
    print(collections.Counter(field["kind"] for f in files.values() for field in f["fields"]))


if __name__ == "__main__":
    main()
