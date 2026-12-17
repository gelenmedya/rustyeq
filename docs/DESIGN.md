# How rustyeq is built

rustyeq is a window over [Equalizer APO](https://sourceforge.net/projects/equalizerapo/). The engine stays Equalizer APO,
because it processes inside Windows' own audio path and adds no latency; rustyeq decides what the tone is and writes the
file the engine reads.

## The parts

| Crate | What it is | Depends on |
|---|---|---|
| `eq-core` | The logic, with no Windows and no window in it: filters, the tone, the chain of filters a tone comes to, the preamp, the config text, speakers, AutoEq's file formats, the spectrum, the springs that move things. | nothing of ours |
| `eq-win` | Windows: finding Equalizer APO and writing into its folder, the tone player for the by-ear tests, listening to what is playing (WASAPI loopback). | `eq-core` |
| `eq-draw` | Pictures, drawn with tiny-skia: the stage, the live landscape, the cards, dials and pills. | `eq-core` |
| `eq-app` | The window (GPUI), the model behind it, settings, tones, fetching from AutoEq, the MCP server. | all three |

The window lays text and hit areas over pictures from `eq-draw`. Each picture is a layer that is drawn again only when
what it shows changes.

## The tone

A tone is a list of bands (peak, low shelf, high shelf, high-pass, low-pass; frequency, gain, Q), a stereo width, and
whether the speaker's protection filter is on. Two of the bands belong to the Bas and Tiz knobs: the knobs and the curve
are two views of the same bands.

From a tone comes a chain:

- `pre`: the output device's correction (a headphone's AutoEq filters), under the tone and not part of its curve;
- `main`: the protection filter, if a speaker is set, and the tone's bands;
- `side`: the width, as an equalizer on the difference between left and right (mid/side), so the centre is left alone.

**The preamp is never set by hand.** It is the highest gain the whole chain can give any frequency (the correction, the
tone, and the width's worst case together), plus half a decibel, turned negative. A tone therefore cannot clip, whoever
set its bands.

The config text is built from checked numbers and validated again before it is written: Equalizer APO silently ignores a
line it cannot parse, and a lost preamp line would be the loudest possible failure.

## Equalizer APO's folder

rustyeq writes one file of its own (`rustyeq.txt`). It touches the engine's `config.txt` only when the user presses
"Tonu aç": the previous content is kept as `config.rustyeq-backup.txt`, once, and `config.txt` becomes a single include
line. If something else rewrites `config.txt` later, the window says so instead of fighting over it.

Three modes are written: the tone; bypass (no filters but the tone's preamp, so that on and off compare at one loudness);
and delta (the processed sound minus the unprocessed one, to hear only what the tone adds or removes).

## Is the tone heard at all

Equalizer APO processes only on the devices it was installed on, and Windows gives a device a new registration when, for
example, it is plugged into another USB port: the new one has no Equalizer APO, and nothing rustyeq writes is heard.
`eq-win::devices` reads, every few seconds, which output devices exist, which carry Equalizer APO (its two effect classes
in the device's `FxProperties`) and which one Windows plays through. The header's dot and a strip on the stage say so;
the Equalizer APO menu lists the devices and opens Equalizer APO's own device selector as administrator. A change there
waits for a restart of Windows, and the window says so until then. Choosing the devices is left to that selector:
writing those registry keys by hand is how audio devices get broken.

## Speakers and headphones

A speaker has a lower limit. Below it the stage is shaded, a high-pass protects the driver, and the Bas shelf starts
where the speaker can still follow. Two tests find things by ear: a stepped tone for the limit, a sweep on which the user
marks where the room booms or swallows sound.

Headphones are picked by name from AutoEq's list, loudspeakers from spinorama.org's. Nothing of either is shipped: the
lists and the picked model's files are fetched from their repositories and kept on disk (spinorama's measurement data is
CC BY-NC-SA 4.0, which is one more reason not to ship it). The correction is a layer of its own, so a saved tone does not belong to
one pair of headphones.

## The live picture

The app listens to the default output through WASAPI loopback, takes an 8192-point spectrum in 64 bands, and draws it
behind the curve: the look of this moment in front, a second of earlier looks sliding back behind it. On a machine where
loopback hears the sound after Equalizer APO, what went in is what is heard with the tone taken back out.

It is paced by the display (at most about sixty looks a second), drawn front to back so that each pixel is painted once,
and only while the window is in front and something is playing.

## MCP

`rustyeq.exe --mcp` is the same program without a window: a Model Context Protocol server over standard input and
output. It loads the settings, applies a change through the same model the window uses (same clamps, same preamp),
writes the tone for the engine and saves the settings. The window re-reads a settings file that changed under it. The
server refuses to change anything on a machine where the user has not handed Equalizer APO to rustyeq.

## Steps back

Every change that is one act marks the state before it; a drag or a turn of the wheel is many changes and one act, so the
view marks its start. A model loaded because the settings changed from outside takes over the steps of the one it replaces.

## Things worth knowing before changing the code

- The window layer is a fork of GPUI's Windows backend that draws frames only when one is wanted. `gpui-kit` is pinned
  so that the fork is really the one built; a test reads the lock file to make sure.
- An image a layer replaces has to be dropped through the window that drew it, or its texture stays in the atlas.
- Text is set at sizes where the dot of this typeface's "i" keeps a pixel row to itself (15 px and above, not 14).
- Tests that need Equalizer APO or a sound device are `#[ignore]`d and say how to run them.
