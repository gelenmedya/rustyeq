# Privacy policy

rustyeq has no telemetry, no analytics, no crash reporting and no accounts. It does not record the sound it hears and does
not collect or send any information about you or how you use it.

It listens to what is playing (WASAPI loopback) only to draw it live in the window; that sound stays in memory and is never
written to disk or sent anywhere.

The connections it can make:

| Connection | When | What is sent |
|---|---|---|
| **Updates** from GitHub (`api.github.com`, `github.com`) | A few seconds after the window opens. Not for the copy installed from rustyfiles' add-on store: the store updates that one | An ordinary request for the list of releases, then the download of the new version |
| **Headphone corrections** from AutoEq (`raw.githubusercontent.com`) | Only when you search the output menu, and when you pick a headphone | An ordinary request for AutoEq's list and for the files of the model you picked |
| **Loudspeaker corrections** from spinorama.org (`api.github.com`, `raw.githubusercontent.com`) | Only when you search the output menu, and when you pick a speaker | An ordinary request for spinorama's list and for the files of the model you picked |
| **Link** to Equalizer APO's download page | Only when you click it | Your browser opens the page |

Downloaded corrections are kept under `%APPDATA%\rustyeq\autoeq`.

## Third parties

When one of the connections above is used, [GitHub's privacy statement](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement)
applies.

## Uninstalling

rustyeq is removed with Windows Settings › Apps › Installed apps › rustyeq › Uninstall (the add-on copy from rustyfiles'
Settings › Add-ons). Your tones and settings stay in `%APPDATA%\rustyeq` until you delete that folder. Equalizer APO's
configuration is not touched by uninstalling: **Go back to the previous setup** in the Equalizer APO menu restores the one
you had before rustyeq, and Equalizer APO is uninstalled on its own.

Questions: open an issue at https://github.com/gelenmedya/rustyeq/issues.
