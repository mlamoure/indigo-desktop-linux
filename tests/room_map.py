"""GTK room editor checks. Run with a display or xvfb-run."""
import runpy
import tempfile
import unittest
from pathlib import Path

setup = runpy.run_path(str(Path(__file__).resolve().parents[1] / "scripts/indigo-setup"), run_name="indigo_setup")


class RoomMapTest(unittest.TestCase):
    def setUp(self):
        self.editor = setup["RoomMap"]()
        self.original = {"studio": "main", "porch": "outside"}
        self.editor.load(self.original, ["main", "upper"])
        self.editor.offer_tags({"kitchen", "level-attic", "room-loft"})

    def test_reassign_and_unassign(self):
        m = self.editor
        self.assertTrue(m.move("porch", "upper"))
        self.assertIn("outside", m.levels)
        self.assertTrue(m.move("kitchen", "main"))
        self.assertTrue(m.move("studio", None))
        self.assertEqual(m.rooms, {"porch": "upper", "kitchen": "main"})
        self.assertEqual(self.original["porch"], "outside")
        self.assertNotIn("kitchen", self.original)
        self.assertFalse(m.move("unknown", "main"))
        self.assertFalse(m.move("main", "upper"))
        self.assertFalse(m.move("porch", "unknown"))

    def test_automatic_levels_and_offline_entry(self):
        m = self.editor
        self.assertTrue(m.move("room-loft", "level-attic"))
        self.assertNotIn("level-attic", m.levels)
        m.search.set_text("guest-bedroom")
        m.add_room(m.search)
        m.new_level.set_text("garden")
        m.add_level(None)
        self.assertTrue(m.move(m.selected, "garden"))
        m.remove_level(None, "garden")
        self.assertIn("garden", m.levels)
        m.move("guest-bedroom", None)
        m.remove_level(None, "garden")
        self.assertNotIn("garden", m.levels)

    def test_save_round_trip_preserves_unrelated_settings(self):
        save = setup["save_settings"]
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "config.json"
            path.write_text('{"endpoint":"https://example.org","excluded":[27]}')
            original = save.__globals__["CONFIG_PATH"]
            try:
                save.__globals__["CONFIG_PATH"] = path
                m = self.editor
                m.move("studio", "upper")
                save("https://example.org", "https://example.org", "", m.rooms, m.levels, True)
                config = setup["read_config"]()
                self.assertEqual(config["rooms"]["studio"], "upper")
                self.assertEqual(config["excluded"], [27])
                self.assertTrue(config["stay_connected"])
            finally:
                save.__globals__["CONFIG_PATH"] = original


if __name__ == "__main__":
    unittest.main()
