<p align="center">
  <b>English</b> ·
  <a href="README.tr.md">Türkçe</a>
</p>

<h1 align="center">rustyeq</h1>

<p align="center">
  <b>A tone control for all of Windows.</b><br>
  Bass, treble, width and a fully parametric curve, with corrections for 6,000 headphones and 1,100 speakers.<br>
  Written in Rust, on top of <a href="https://sourceforge.net/projects/equalizerapo/">Equalizer APO</a>: no added latency.
</p>

<img alt="rustyeq: the tone window with the Bass and Treble dials, a parametric curve with its bands, and the playing sound drawn live behind it" src="docs/screenshot.png" width="100%">

<p align="center">
  <a href="https://github.com/gelenmedya/rustyeq/releases/latest"><img alt="Latest version" src="https://img.shields.io/github/v/release/gelenmedya/rustyeq?label=download&labelColor=232326&color=ff6a1a"></a>
  <a href="https://github.com/gelenmedya/rustyeq/releases"><img alt="Downloads" src="https://img.shields.io/github/downloads/gelenmedya/rustyeq/total?labelColor=232326&color=3d3d44"></a>
  <img alt="Windows 10 and 11" src="https://img.shields.io/badge/Windows-10_%7C_11-3d3d44?labelColor=232326">
  <img alt="49 languages" src="https://img.shields.io/badge/languages-49-3d3d44?labelColor=232326">
  <a href="LICENSE"><img alt="MIT license" src="https://img.shields.io/badge/license-MIT-3d3d44?labelColor=232326"></a>
</p>

<p align="center">
  <a href="https://github.com/gelenmedya/rustyeq/releases/latest"><img alt="Download for Windows" src="https://img.shields.io/badge/Download_for_Windows-FF6A1A?style=for-the-badge&logo=windows11&logoColor=white"></a>
  <a href="https://sourceforge.net/projects/equalizerapo/"><img alt="Get Equalizer APO first" src="https://img.shields.io/badge/First:_Equalizer_APO-232326?style=for-the-badge&logo=sourceforge&logoColor=white"></a>
  <br>
  <a href="https://discord.gg/rustyfiles"><img alt="Join the Discord" src="https://img.shields.io/badge/Discord-5865F2?style=flat-square&logo=discord&logoColor=white"></a>
  <a href="https://github.com/sponsors/gelenmedya"><img alt="Sponsor on GitHub" src="https://img.shields.io/badge/Sponsor-EA4AAA?style=flat-square&logo=githubsponsors&logoColor=white"></a>
  <a href="https://www.buymeacoffee.com/ozerguzel"><img alt="Buy me a coffee" src="https://img.shields.io/badge/Buy_me_a_coffee-FFDD00?style=flat-square&logo=buymeacoffee&logoColor=black"></a>
  <br>
  <sub>Made by one person, the author of <a href="https://github.com/gelenmedya/rustyfiles">rustyfiles</a>. If rustyeq makes your music sound better, please consider supporting it.</sub>
</p>

<table>
  <tr>
    <td width="33%" valign="top">
      <b>Every sound on the PC</b><br>
      Music, films, games and calls go through the same tone. Equalizer APO processes it inside
      Windows' own audio path, so nothing is added to the latency.
    </td>
    <td width="33%" valign="top">
      <b>Your headphones by name</b><br>
      Type the model: its correction comes from AutoEq or spinorama.org and sits under your
      tone as a layer of its own. Your bass and treble stay yours.
    </td>
    <td width="33%" valign="top">
      <b>Free and yours</b><br>
      No account, no ads, it records nothing and sends nothing. MIT licensed, every line here
      to read.
    </td>
  </tr>
</table>

## What it does

- **A fully parametric curve.** Double-click to add a band, drag it, narrow it with the wheel. Change the selected band's
  kind (peak, low shelf, high shelf, high-pass, low-pass) and its Hz, dB and Q from the bar, or type them ("1k", "2.5").
- **No clipping.** The preamp is computed for you, and the window says how much loudness it cost.
- **Pick your headphones or speakers by name.** Corrections for about 6,000 headphones come from
  [AutoEq](https://github.com/jaakkopasanen/AutoEq) and for about 1,100 loudspeakers from
  [spinorama.org](https://www.spinorama.org). A headphone's measured response can be drawn on the curve too.
- **Undo and redo.** <kbd>Ctrl</kbd>+<kbd>Z</kbd>, <kbd>Ctrl</kbd>+<kbd>Y</kbd> or the two buttons at the bottom; what an
  AI assistant changed can be taken back as well.
- **For loudspeakers:** the range they cannot play is shown and a protection filter is on by default. Two by-ear tests find
  their lower limit and where the room booms.
- **The playing sound is drawn live:** what goes in, what comes out and what the tone lifts.
- **Switch the tone off and on, or hear only the difference.** Ready-made tones and your own saved ones.
- **Equalizer APO's state at a glance.** A green dot in the header means the tone is heard. Otherwise its menu says why
  (which output Windows plays through, which devices carry Equalizer APO) and opens Equalizer APO's device selector.
- **Use it with AI (MCP).** Your assistant can read and change the tone and look at what is playing.
- **49 languages**, following Windows'.

## Install

1. Install [Equalizer APO](https://sourceforge.net/projects/equalizerapo/) and tick the sound device you listen on during
   its setup.
2. Download `rustyeq-win-Setup.exe` from the [latest release](https://github.com/gelenmedya/rustyeq/releases/latest) and run
   it. It isn't code-signed yet: if Windows says "Windows protected your PC", click **More info**, then **Run anyway**.
3. Open rustyeq and press **Switch the tone on**. Equalizer APO's configuration at that moment is kept as
   `config.rustyeq-backup.txt`; **Go back to the previous setup** in the Equalizer APO menu puts it back.
4. If the **Equalizer APO** dot in the header is red, the tone isn't heard: use **Choose devices** in its menu to install
   Equalizer APO on the device that is playing, and restart the PC. Plugging a sound card into another USB port also makes
   Windows register a new device, and Equalizer APO has to be installed on it again.

Windows 10 or 11 is required. rustyeq updates itself from the releases here.

**From rustyfiles' add-on store:** in [rustyfiles](https://github.com/gelenmedya/rustyfiles), Settings › Add-ons › rustyeq ›
**Install**. Equalizer APO has to be installed first, as above; the add-on doesn't install it. The store updates this copy,
and rustyeq doesn't check for updates on its own. Steps 3 and 4 are the same.

## Use it with AI (MCP)

`rustyeq.exe --mcp` runs as a [Model Context Protocol](https://modelcontextprotocol.io) server. The window doesn't have to
be open; if it is, a change shows up in it within a second. **Copy the AI assistant connection** in the tone menu puts the settings
your assistant needs on the clipboard:

```json
{
  "mcpServers": {
    "rustyeq": {
      "command": "C:\\Users\\<you>\\AppData\\Local\\rustyeq\\current\\rustyeq.exe",
      "args": ["--mcp"]
    }
  }
}
```

Tools: `get_tone`, `set_tone`, `list_tones`, `apply_tone`, `save_tone`, `search_outputs`, `set_output`,
`get_playing_sound`. Every change goes through the same limits and the same automatic preamp as one made by hand. The
server doesn't take over Equalizer APO's configuration by itself: press **Switch the tone on** in the window first.
`get_tone` also says which device Windows plays through and whether Equalizer APO is installed on it.

## What it does and doesn't do

- It records nothing and sends nothing. It listens to the playing sound for the live picture; what it hears stays in memory.
- It reaches the network for two things only: the update check (GitHub Releases), and, when you search in the output menu,
  the lists of AutoEq and spinorama and the files of the model you pick (GitHub). Downloads are kept under
  `%APPDATA%\rustyeq\autoeq`. Details: [PRIVACY.md](PRIVACY.md).
- It touches Equalizer APO's `config.txt` only when you press **Switch the tone on**; uninstalling doesn't touch it.

<details>
<summary><b>Build from source</b></summary>

You need [Rust](https://rustup.rs) (stable) and the Visual Studio Build Tools with the "Desktop development with C++"
workload.

```powershell
git clone https://github.com/gelenmedya/rustyeq
cd rustyeq
cargo run -p eq-app
cargo test --workspace
powershell -ExecutionPolicy Bypass -File scripts\pack.ps1     # the installer, needs vpk
```

To try the app without touching your real configuration, the `RUSTYEQ_APO_DIR` (a folder, or `none` for "not installed")
and `RUSTYEQ_CONFIG_DIR` environment variables point it at other folders. Tests that need Equalizer APO itself are marked
`#[ignore]`. How it is built and why: [docs/DESIGN.md](docs/DESIGN.md).

| Crate | What it holds |
|---|---|
| `crates/eq-core` | The logic, with no Windows and no window in it: filters, the tone, the preamp, the config text, AutoEq's formats, the spectrum |
| `crates/eq-win` | Windows: finding Equalizer APO and writing into its folder, the tone player for the by-ear tests, listening to what is playing |
| `crates/eq-draw` | The pictures, drawn with tiny-skia: the stage, the live landscape, the cards, dials and pills |
| `crates/eq-app` | The window (GPUI), settings, tones, fetching from AutoEq and spinorama, the MCP server |

</details>

## Contributing

Bug reports and pull requests are welcome: see [CONTRIBUTING.md](CONTRIBUTING.md). Security problems go privately, as
[SECURITY.md](SECURITY.md) explains. Questions and ideas: [Discussions](https://github.com/gelenmedya/rustyeq/discussions)
or the [Discord](https://discord.gg/rustyfiles) rustyeq shares with rustyfiles.

## Supporters

rustyeq is free and stays free. If you'd like to support its work:
[GitHub Sponsors](https://github.com/sponsors/gelenmedya) or [Buy Me a Coffee](https://buymeacoffee.com/ozerguzel). Thank you!

## Thanks and licenses

- rustyeq: MIT ([LICENSE](LICENSE)).
- Headphone corrections and measurements: [AutoEq](https://github.com/jaakkopasanen/AutoEq) (Jaakko Pasanen, MIT) and the
  measurement sources it gathers (oratory1990, crinacle, Rtings and others). rustyeq doesn't carry this data; it downloads
  what you pick.
- Loudspeaker corrections: [spinorama.org](https://www.spinorama.org) ([repository](https://github.com/spinorama-org/spinorama)).
  The measurement data is licensed [CC BY-NC-SA 4.0](https://creativecommons.org/licenses/by-nc-sa/4.0/): non-commercial
  use, with credit. Who measured it (Audio Science Review, Erin's Audio Corner, manufacturers) is shown next to the model
  you pick. rustyeq doesn't carry this data either.
- Audio engine: [Equalizer APO](https://sourceforge.net/projects/equalizerapo/) (GPL v2), installed separately.
- Interface: [GPUI](https://www.gpui.rs) and gpui-component. Install and updates: [Velopack](https://velopack.io) (MIT).
- Fonts: Bricolage Grotesque and Cal Sans UI (SIL Open Font License 1.1, their texts in `crates/eq-app/assets/fonts`).
