"""Release bundles contain runtime assets and reject escaping symlinks."""

import json
import os
import plistlib
import sys
from pathlib import Path

import pytest

from tests.tools.conftest import write_file
from tests.tools.support import binary_dir, executable_name, write_manifest

pytestmark = pytest.mark.rust


@pytest.mark.skipif(os.name == "nt", reason="POSIX symlink fixture")
def test_verify_rejects_a_symlink_escaping_the_bundle(tools_sandbox, bundle_factory, tmp_path):
    bundle = bundle_factory("escaping-link")
    target = tmp_path / "outside.txt"
    target.write_text("external file\n")
    (bundle / "outside-link").symlink_to("../outside.txt")
    write_manifest(bundle)

    result = tools_sandbox.run("verify", "--bundle", bundle, check=False)

    assert result.returncode != 0
    assert "symlink escapes root" in result.stderr
    assert target.read_text() == "external file\n"


def test_package_assembles_platform_runtime_assets_tool_and_reproducible_source(
    tools_sandbox, local_upstream, recording_cargo
):
    _, revision = local_upstream
    fixtures = {
        "pyproject.toml": '[project]\nname = "fixture-tests"\n',
        "uv.lock": "version = 1\n",
        "tests/containers/ssh/Dockerfile": "FROM fixture\n",
        "tests/lua/configuration.lua": "return {}\n",
        "tests/tools/test_example.py": "def test_example(): pass\n",
    }
    for name, contents in fixtures.items():
        write_file(tools_sandbox.root, name, contents)
    write_file(tools_sandbox.root, "tests/__pycache__/generated.pyc", "generated\n")
    signer = "B" * 40
    if sys.platform == "darwin":
        (recording_cargo.parent / "identities.txt").write_text(
            f'  1) {signer} "Developer ID Application: Fixture Person (TEAM123456)"\n'
        )

    result = tools_sandbox.json("--upstream", revision, "package", "--no-archive")

    bundle = Path(result["bundle"])
    binaries = binary_dir(bundle)
    names = (
        "dot-term-gui",
        "dot-term",
        "dot-term-mux-server",
        "strip-ansi-escapes",
        "dot-term-store",
        "dot-term-cli",
    )
    for name in names:
        assert (binaries / executable_name(name)).is_file()
    resources = (
        bundle / "DotTerm.app/Contents/Resources" if sys.platform == "darwin" else bundle / "share"
    )
    marker_dir = resources if sys.platform == "darwin" else binaries
    marker = json.loads((marker_dir / "bundle.json").read_text())
    assert (marker_dir / marker["root"]).resolve() == bundle.resolve()
    assert bundle / marker["tool"] == binaries / executable_name("dot-term-cli")
    assert marker["mux_digest"] == json.loads((bundle / "build.json").read_text())["mux_digest"]
    assert marker["mux_digest"]
    assert (resources / "licenses/WezTerm-LICENSE.md").is_file()
    assert (resources / "plugin/init.lua").is_file()
    for name, contents in fixtures.items():
        assert (bundle / "source" / name).read_text() == contents
    assert not (bundle / "source/tests/__pycache__").exists()
    if sys.platform == "darwin":
        assert (resources / "wezterm.sh").is_file()
        assert (resources / "shell-completion/bash").is_file()
        plist = plistlib.loads((bundle / "DotTerm.app/Contents/Info.plist").read_bytes())
        assert plist["CFBundleName"] == "DotTerm"
        assert plist["CFBundleDisplayName"] == "DotTerm"
        version = tools_sandbox.run("--version").stdout.split()[-1]
        assert plist["CFBundleShortVersionString"] == version
        assert (resources / "terminal.icns").read_bytes().startswith(b"icns")
        assert (resources / "Assets.car").read_bytes().startswith(b"BOMStore")
        calls = [
            json.loads(line)
            for line in (recording_cargo.parent / "codesign.jsonl").read_text().splitlines()
        ]
        signed = [call for call in calls if "--sign" in call]
        app = Path(calls[-1][-1])
        assert app.name == "DotTerm.app"
        assert [Path(call[-1]).relative_to(app) for call in signed] == [
            *(Path("Contents/MacOS") / name for name in sorted(names) if name != "dot-term-gui"),
            Path("."),
        ]
        assert all(call[call.index("--sign") + 1] == signer for call in signed)
        assert all(call[call.index("--options") + 1] == "runtime" for call in signed)
        assert all("--timestamp=none" in call for call in signed)
        assert calls[-1] == ["--verify", "--deep", "--strict", str(app)]
    elif sys.platform.startswith("linux"):
        assert (bundle / "etc/profile.d/wezterm.sh").is_file()
        assert (bundle / "share/bash-completion/completions/wezterm").is_file()
        assert (bundle / "share/zsh/site-functions/_wezterm").is_file()
        desktop = (resources / "wezterm.desktop").read_text()
        assert "Name=DotTerm\n" in desktop
        assert "TryExec=dot-term\n" in desktop
        assert "Exec=dot-term start --cwd .\n" in desktop
        assert (resources / "icons/terminal.png").read_bytes().startswith(b"\x89PNG")
    tools_sandbox.run("verify", "--bundle", bundle)


@pytest.mark.skipif(sys.platform != "darwin", reason="macOS notarization")
@pytest.mark.parametrize("status", ["Accepted", "Invalid"])
def test_package_ships_only_an_accepted_and_stapled_app(
    tools_sandbox, local_upstream, recording_cargo, status
):
    _, revision = local_upstream
    for name in ("pyproject.toml", "uv.lock"):
        write_file(tools_sandbox.root, name, "")
    directory = recording_cargo.parent
    (directory / "identities.txt").write_text(
        f'  1) {"B" * 40} "Developer ID Application: Fixture Person (TEAM123456)"\n'
    )
    xcrun = directory / "xcrun"
    xcrun.write_text(
        f"#!{sys.executable}\n"
        "import json, pathlib, sys\n"
        "tool, operation, *arguments = sys.argv[1:]\n"
        "if operation == 'submit':\n"
        "    assert arguments[:4] == ['--keychain-profile', 'fixture', '--keychain', 'fixture.db']\n"
        "    assert pathlib.Path(arguments[4]).is_file()\n"
        f"    print(json.dumps({{'id': 'fixture-id', 'status': {status!r}}}))\n"
        "elif operation == 'log':\n"
        "    print('hardened runtime missing')\n"
        "elif operation == 'staple':\n"
        "    (pathlib.Path(arguments[0]) / 'Contents/CodeResources').write_text('ticket')\n"
    )
    xcrun.chmod(0o755)
    output = tools_sandbox.root / "dist"

    result = tools_sandbox.run(
        "--upstream",
        revision,
        "package",
        "--notarize",
        "fixture",
        "--keychain",
        "fixture.db",
        "--output",
        output,
        check=False,
    )

    signed = [
        call
        for call in map(json.loads, (directory / "codesign.jsonl").read_text().splitlines())
        if "--sign" in call
    ]
    assert all("--timestamp" in call for call in signed)
    bundles = [path for path in output.iterdir() if path.name.startswith("dot-term-")]
    if status == "Invalid":
        assert result.returncode != 0
        assert "hardened runtime missing" in result.stderr
        assert bundles == []
    else:
        assert result.returncode == 0, result.stderr
        bundle = next(path for path in bundles if path.is_dir())
        assert (bundle / "DotTerm.app/Contents/CodeResources").read_text() == "ticket"
        assert bundle.with_name(f"{bundle.name}.zip").is_file()
        tools_sandbox.run("verify", "--bundle", bundle)
