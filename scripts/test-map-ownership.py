#!/usr/bin/env python3
"""Exercise ownership discovery using the actual parsers and small synthetic inputs."""

from collections import defaultdict
from pathlib import Path
import runpy
import tempfile
import unittest

audit = runpy.run_path(str(Path(__file__).with_name("map-ownership.py")))


class OwnershipTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.exports = {}

    def scan(self, suffix, text):
        path = Path(self.tmp.name) / ("Example." + suffix)
        path.write_text(text)
        entry = dict(layer="cutout-mobile-ffi", fields=[], storage=[], calls=[], mutations=[], exports=[])
        lang = audit["LANG"][path.suffix]
        _, nodes = next(audit["syntax"](lang, [str(path)]))
        targets = defaultdict(list, self.exports)
        audit["collect"](str(path), nodes, entry, targets)
        self.exports = targets
        return entry

    def test_fields_exclude_locals_and_computed_values_are_distinct(self):
        data = self.scan("swift", """class Model {
    private var queryGeneration = 0
    var stamp: Int { queryGeneration }
    func load() {
        var scratch = 0
        queryGeneration &+= 1
    }
}
""")
        token, stamp = data["fields"]
        self.assertEqual(token["kind"], "Review ordering")
        self.assertEqual(token["writers"], [["load", 6]])
        self.assertEqual(stamp["kind"], "Computed")

    def test_nested_owners_and_kotlin_writes(self):
        data = self.scan("kt", """class Client(val name: String) {
    private var revision = 0
    fun next() { ++revision }
    class Attempt {
        var revision = 1
        fun reset() { revision = 0 }
    }
}
""")
        self.assertEqual(
            [(f["owner"], f["writers"]) for f in data["fields"] if f["name"] == "revision"],
            [("Client", [["next", 3]]), ("Attempt", [["reset", 6]])],
        )

    def test_match_exported_names_and_ignore_test_module(self):
        data = self.scan("rs", """pub struct Store { revision: u64 }
#[uniffi::export]
impl Store {
    pub fn read_stamp(&mut self) { self.revision = 1; }
}
#[cfg(test)]
mod tests { struct Fixture { test_only: bool } }
""")
        self.assertEqual(data["mutations"], [["Store", "read_stamp", 4]])
        self.assertEqual(len(data["fields"]), 1)
        self.assertEqual(data["fields"][0]["writers"], [["read_stamp", 4]])
        client = self.scan("swift", """class Model {
    func read() {
        withDatabase { store in
            store.readStamp()
        }
    }
}
""")
        self.assertEqual([c[2] for c in client["calls"]], [4])
        self.assertEqual(client["calls"][0][4][0][2:], ["Store", "read_stamp"])

    def test_graph_filters_test_and_cross_language_name_collisions(self):
        files = {"a.rs": {"excluded": {9}}, "b.kt": {"excluded": set()}}
        graph = {
            "entities": [
                dict(id=name, name=name, entityType="function", startLine=line, filePath=path)
                for name, line, path in [("source", 1, "a.rs"), ("live", 5, "a.rs"),
                                         ("test", 9, "a.rs"), ("other", 3, "b.kt")]
            ],
            "edges": [
                dict(fromEntity="source", toEntity=name, refType="calls")
                for name in ["live", "test", "other"]
            ],
        }
        audit["add_calls"](files, graph)
        self.assertEqual(files["a.rs"]["edges"], [("source", 1, "a.rs", "live", 5)])


if __name__ == "__main__":
    unittest.main()
