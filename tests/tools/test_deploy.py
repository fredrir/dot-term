"""Desktop application replacement through the production CLI."""

import json
import sys

import pytest

from tests.tools.support import binary_dir, executable_name

pytestmark = pytest.mark.rust

LINKED_BINARIES = (
    "dot-term",
    "dot-term-gui",
    "dot-term-mux-server",
    "dot-term-cli",
    "dot-term-store",
    "strip-ansi-escapes",
)


@pytest.fixture
def sandbox_home(tools_sandbox, tmp_path):
    """The default `~/.local/bin` placement must not touch the real home directory."""
    tools_sandbox.env["HOME"] = str(tmp_path / "home")
    tools_sandbox.env.pop("DOT_TERM_BIN")
    return tools_sandbox


def state(root, name):
    return json.loads((root / f"{name}.json").read_text())


def installed(sandbox, version, name):
    return binary_dir(sandbox.install / f"versions/{version}") / executable_name(name)


@pytest.mark.skipif(sys.platform != "darwin", reason="macOS application bundle placement")
def test_deploy_preserves_a_foreign_application_once_and_refreshes_its_own_copies(
    sandbox_home, bundle_factory, tmp_path
):
    applications = tmp_path / "Applications"
    app = applications / "DotTerm.app"
    (app / "Contents/MacOS").mkdir(parents=True)
    (app / "Contents/Info.plist").write_text("stock")
    (app / "Contents/MacOS/dot-term-gui").write_text("stock binary")
    legacy = applications / "WezTerm.app"
    (legacy / "Contents/Resources").mkdir(parents=True)
    (legacy / "Contents/Resources/bundle.json").write_text("{}")
    bin_dir = tmp_path / "home/.local/bin"
    bin_dir.mkdir(parents=True)
    (bin_dir / "wezterm").symlink_to(app / "Contents/MacOS/wezterm")
    (bin_dir / "wezterm-gui").symlink_to(app / "Contents/MacOS/wezterm-gui")
    foreign_mux = tmp_path / "stock-mux"
    foreign_mux.write_text("stock")
    (bin_dir / "wezterm-mux-server").symlink_to(foreign_mux)

    result = sandbox_home.json("deploy", "--bundle", bundle_factory("first"), "--app", app)

    assert state(sandbox_home.install, "active")["id"] == "first"
    assert result["app"]["replaced"]["kind"] == "foreign"
    assert not legacy.exists()
    assert not (bin_dir / "wezterm").exists()
    assert not (bin_dir / "wezterm").is_symlink()
    assert not (bin_dir / "wezterm-gui").exists()
    assert not (bin_dir / "wezterm-gui").is_symlink()
    assert (bin_dir / "wezterm-mux-server").resolve() == foreign_mux.resolve()
    preserved = sandbox_home.install / "replaced/DotTerm.app"
    assert (preserved / "Contents/Info.plist").read_text() == "stock"
    gui = app / "Contents/MacOS" / executable_name("dot-term-gui")
    assert gui.read_bytes() == installed(sandbox_home, "first", "dot-term-gui").read_bytes()
    assert (app / "Contents/Resources/bundle.json").is_file()

    result = sandbox_home.json("deploy", "--bundle", bundle_factory("second"), "--app", app)

    assert state(sandbox_home.install, "active")["id"] == "second"
    assert result["app"]["replaced"]["kind"] == "previous"
    assert gui.read_bytes() == installed(sandbox_home, "second", "dot-term-gui").read_bytes()
    assert (preserved / "Contents/Info.plist").read_text() == "stock"
    assert [path.name for path in applications.iterdir()] == ["DotTerm.app"]
    for name in LINKED_BINARIES:
        link = tmp_path / "home/.local/bin" / name
        assert link.is_symlink()
        assert link.resolve() == (app / "Contents/MacOS" / executable_name(name)).resolve()


@pytest.mark.skipif(sys.platform != "linux", reason="XDG desktop entry and PATH link placement")
def test_deploy_shadows_the_packaged_desktop_entry_and_cli_once(
    sandbox_home, bundle_factory, tmp_path
):
    entry = tmp_path / "share/applications/org.wezfurlong.wezterm.desktop"
    entry.parent.mkdir(parents=True)
    entry.write_text("[Desktop Entry]\nName=Stock\n")
    bin_dir = tmp_path / "bin"
    bin_dir.mkdir()
    (bin_dir / "dot-term").write_text("stock cli")
    (bin_dir / "wezterm").symlink_to(sandbox_home.install / "versions/old/bin/wezterm")
    (bin_dir / "wezterm-gui").write_text("foreign gui")

    result = sandbox_home.json(
        "deploy", "--bundle", bundle_factory("first"), "--app", entry, "--bin", bin_dir
    )

    assert state(sandbox_home.install, "active")["id"] == "first"
    text = entry.read_text()
    assert "Name=DotTerm\n" in text
    assert f'Exec="{sandbox_home.install / "dot-term-launcher"}" launch\n' in text
    assert "StartupWMClass=org.wezfurlong.wezterm" in text
    assert result["app"]["replaced"]["kind"] == "foreign"
    replaced = sandbox_home.install / "replaced"
    assert (
        replaced / "org.wezfurlong.wezterm.desktop"
    ).read_text() == "[Desktop Entry]\nName=Stock\n"
    assert (replaced / "dot-term").read_text() == "stock cli"
    assert not (bin_dir / "wezterm").is_symlink()
    assert (bin_dir / "wezterm-gui").read_text() == "foreign gui"
    for name in LINKED_BINARIES:
        link = bin_dir / name
        assert link.is_symlink()
        assert link.resolve() == installed(sandbox_home, "first", name).resolve()
    assert [link["replaced"] for link in result["links"][: len(LINKED_BINARIES)]] == [
        {"kind": "foreign", "preserved": str(replaced / "dot-term")},
        *[None] * (len(LINKED_BINARIES) - 1),
    ]

    result = sandbox_home.json(
        "deploy", "--bundle", bundle_factory("second"), "--app", entry, "--bin", bin_dir
    )

    assert state(sandbox_home.install, "active")["id"] == "second"
    assert result["app"]["replaced"]["kind"] == "previous"
    assert all(link["replaced"] == {"kind": "previous"} for link in result["links"])
    for name in LINKED_BINARIES:
        assert (bin_dir / name).resolve() == installed(sandbox_home, "second", name).resolve()
    assert (replaced / "dot-term").read_text() == "stock cli"
    assert sorted(path.name for path in bin_dir.iterdir()) == sorted(
        [*LINKED_BINARIES, "wezterm-gui"]
    )
    # update-desktop-database may add its cache beside the entry; no retired copies remain.
    assert not [path.name for path in entry.parent.iterdir() if ".retired-" in path.name]


def placement(tmp_path):
    if sys.platform == "darwin":
        app = tmp_path / "Applications/DotTerm.app"
        (app / "Contents/MacOS").mkdir(parents=True)
        return app
    return tmp_path / "share/applications/org.wezfurlong.wezterm.desktop"


@pytest.mark.skipif(sys.platform not in ("darwin", "linux"), reason="application placement")
def test_rollback_places_the_previous_version_again(sandbox_home, bundle_factory, tmp_path):
    app = placement(tmp_path)
    bin_dir = tmp_path / "bin"
    for name in ("first", "second"):
        sandbox_home.run("deploy", "--bundle", bundle_factory(name), "--app", app, "--bin", bin_dir)

    result = sandbox_home.json("deploy", "--rollback", "--app", app, "--bin", bin_dir)

    assert state(sandbox_home.install, "active")["id"] == "first"
    assert state(sandbox_home.install, "previous")["id"] == "second"
    assert result["installed"].endswith("/versions/first")
    for name in LINKED_BINARIES:
        assert (bin_dir / name).read_bytes() == installed(sandbox_home, "first", name).read_bytes()


@pytest.mark.skipif(sys.platform not in ("darwin", "linux"), reason="PATH link placement")
def test_mux_bundle_links_only_the_cli_and_server(sandbox_home, bundle_factory, tmp_path):
    app = placement(tmp_path)
    bin_dir = tmp_path / "bin"

    result = sandbox_home.json(
        "deploy", "--bundle", bundle_factory("mux", role="mux"), "--app", app, "--bin", bin_dir
    )

    assert result["app"] is None
    assert not app.exists() or not any((app / "Contents/MacOS").iterdir())
    assert sorted(path.name for path in bin_dir.iterdir()) == [
        "dot-term",
        "dot-term-cli",
        "dot-term-mux-server",
    ]
    assert not (sandbox_home.install / "dot-term").exists()
    assert not (sandbox_home.install / "dot-term.desktop").exists()
