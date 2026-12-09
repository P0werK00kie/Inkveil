<!-- Draft notes: edit before publishing. -->

## What's new

- …

## Downloads

| Platform | Desktop app | Command line |
| --- | --- | --- |
| Windows (x64) | `…_x64-setup.exe` (installer) or `…_x64_en-US.msi` | `inkveil-…-x86_64-pc-windows-msvc.zip` |
| macOS (Apple silicon and Intel) | `…_universal.dmg` | `inkveil-…-universal-apple-darwin.tar.gz` |
| Linux (x64) | `.AppImage`, `.deb` or `.rpm` | `inkveil-…-x86_64-unknown-linux-gnu.tar.gz` |

Check your download against `SHA256SUMS`:

- macOS / Linux: `shasum -a 256 -c SHA256SUMS --ignore-missing`
- Windows (PowerShell): `Get-FileHash .\<file>` and compare with the line in `SHA256SUMS`

## These builds are not code-signed yet

Your system will warn you the first time you open them:

- **Windows:** SmartScreen says "Windows protected your PC". Click **More info**, then **Run anyway**.
- **macOS:** Gatekeeper says the app "cannot be opened" or "is damaged". Right-click (or Control-click) the app in Finder and choose **Open**, then **Open** again. If that does not work, run `xattr -dr com.apple.quarantine /Applications/Inkveil.app` in Terminal. On recent macOS you may instead need **System Settings → Privacy & Security → Open Anyway**.

Only do this for files whose checksum matches `SHA256SUMS`.
