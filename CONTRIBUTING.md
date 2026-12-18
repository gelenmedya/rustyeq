# Contributing to rustyeq

Thanks for wanting to help!

## Where to start

- **Bugs and requests:** [open an issue](https://github.com/gelenmedya/rustyeq/issues/new/choose). Ideas and questions go
  to [Discussions](https://github.com/gelenmedya/rustyeq/discussions).
- **Security problems:** never in public: see [SECURITY.md](SECURITY.md).
- **Something to work on:** any open issue is fair game. If it is big, say in the issue that you are on it, so two people
  don't build the same thing.

## Building

You need [Rust](https://rustup.rs) (stable) and the Visual Studio Build Tools with the "Desktop development with C++"
workload.

```
cargo run -p eq-app          # run it
cargo test --workspace       # the tests
```

Try your change without touching your real Equalizer APO configuration or your own tones:

```
$env:RUSTYEQ_APO_DIR = "$env:TEMP\eq-apo"; $env:RUSTYEQ_CONFIG_DIR = "$env:TEMP\eq-test"
cargo run -p eq-app
```

`RUSTYEQ_APO_DIR=none` makes the app behave as if Equalizer APO were not installed. Tests that need Equalizer APO and a
sound device are marked `#[ignore]`. How the app is put together: [docs/DESIGN.md](docs/DESIGN.md).

## Pull requests

- **One change per pull request.** Small and focused pull requests are reviewed and merged fastest.
- **Say what was wrong and how you tried the fix**, with a picture for anything visible. If it changes how something
  sounds, say what you listened on.
- **Please try it yourself before you send it**, as far as you can. If you could not (no Equalizer APO at hand, no
  speakers), just say so.
- **Commit titles:** short and plain English, under 72 characters.
- **Code comments** explain *why*, in plain English, the way the code around them does. Please don't reformat files you
  didn't change.
- **Tests:** add one for logic that can break (filters, the preamp, the config text, parsing AutoEq's files). The tests
  must pass.

## Texts in the interface

The interface is written in Turkish and shown in 49 languages. A new text goes through `t!("...")` with its Turkish
wording, plus its English in `crates/eq-app/src/i18n_en.rs`; if you don't know Turkish, write the English and say so in
the pull request: the maintainer words the Turkish and updates the other languages in `crates/eq-app/locales/`.

## License

rustyeq is MIT licensed. By sending a pull request you agree that your contribution is released under the same license.
