"""Exercise desktop preferences with an isolated XDG directory and simulated shell."""
import json
import runpy
import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

ROOT = Path(__file__).resolve().parents[1]
setup = runpy.run_path(str(ROOT / "scripts/indigo-setup"), run_name="indigo_setup")


class GeneralTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        base = Path(directory.name)
        self.launcher = base / "applications/indigo.desktop"
        self.startup = base / "autostart/indigo.desktop"
        self.plugin = base / "plugins/indigo.desktop"
        self.launcher.parent.mkdir()
        self.launcher.write_text("[Desktop Entry]\nType=Application\nName=Indigo\nExec=indigo-desktop\n")
        self.enabled = False
        self.commands = []

        def command(*args):
            self.commands.append(args)
            if args[-1] == "listPlugins":
                return json.dumps([{"id": "indigo.desktop", "enabled": self.enabled}])
            if args[:2] == ("omarchy", "plugin") and args[2] in ("enable", "disable"):
                self.enabled = args[2] == "enable"
            return ""

        self.scope = setup["apply_preferences"].__globals__
        overrides = patch.dict(self.scope, LAUNCHER=self.launcher, AUTOSTART=self.startup,
                               PLUGIN=self.plugin, BAR_FILES=ROOT / "omarchy", shell_command=command)
        overrides.start()
        self.addCleanup(overrides.stop)

    def test_login_is_independent(self):
        save = Mock()
        setup["apply_preferences"](None, False, False, True, save)
        self.assertTrue(setup["login_enabled"]())
        self.assertEqual(self.startup.read_bytes(), self.launcher.read_bytes())
        save.assert_called_once()
        self.assertFalse(self.commands)
        setup["apply_preferences"](None, False, True, False, save)
        self.assertFalse(self.startup.exists())

    def test_unavailable_shell(self):
        with patch("shutil.which", return_value=None):
            self.assertIsNone(setup["bar_enabled"]())
        self.assertFalse(self.commands)

    def test_install_and_toggle_widget(self):
        with patch("shutil.which", return_value="/usr/bin/omarchy"):
            setup["apply_preferences"](False, True, False, False, Mock())
            self.assertTrue(setup["bar_enabled"]())
            self.assertTrue((self.plugin / "manifest.json").exists())
            self.assertTrue((self.plugin / "BarWidget.qml").exists())
            self.assertFalse(self.startup.exists())
            setup["apply_preferences"](True, False, False, False, Mock())
            self.assertFalse(setup["bar_enabled"]())
            self.assertTrue((self.plugin / "manifest.json").exists())

    def test_no_change_does_not_touch_shell(self):
        setup["apply_preferences"](True, True, False, False, Mock())
        self.assertFalse(self.commands)
        self.assertFalse(self.startup.exists())

    def test_failed_save_restores_switches(self):
        with patch("shutil.which", return_value="/usr/bin/omarchy"), self.assertRaises(OSError):
            setup["apply_preferences"](False, True, False, True, Mock(side_effect=OSError()))
        self.assertFalse(self.enabled)
        self.assertFalse(self.startup.exists())


if __name__ == "__main__":
    unittest.main()
