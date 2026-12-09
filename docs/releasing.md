# Releasing

Releases are built by `.github/workflows/release.yml` when a version tag is
pushed. It creates a **draft** GitHub Release with:

- the desktop app: Windows NSIS `.exe` and `.msi`, macOS universal `.dmg`,
  Linux `.AppImage`, `.deb` and `.rpm`;
- the CLI: Windows x86_64 `.zip`, macOS universal and Linux x86_64 `.tar.gz`
  (each with `LICENSE`, `README.md` and `SECURITY.md`);
- `SHA256SUMS` covering every file above.

Nothing is published until you publish the draft.

## Steps

1. Set the same version in all three places:
   `Cargo.toml` (`[workspace.package] version`), `app/src-tauri/tauri.conf.json`
   and `app/package.json`. Run `cargo check` so `Cargo.lock` picks it up, and
   `tools/check_version.sh` to confirm.
2. Commit, merge to `main`, and wait for CI to pass.
3. Tag the merge commit and push the tag:

   ```bash
   git tag -a v0.1.0 -m "Inkveil 0.1.0"
   git push origin v0.1.0
   ```

   The workflow refuses to build if the tag and the version disagree.
4. When the workflow finishes, open the draft release on GitHub:
   - check every file listed above is attached (9 files plus `SHA256SUMS`);
   - download a few, check them against `SHA256SUMS`, and try them;
   - edit the notes (the template is `.github/release-notes.md`).
5. Publish the draft.

If a job fails, fix the problem, delete the draft release and the tag, and tag
again. Re-running the workflow on the same tag also works: uploads replace
existing files.

## Code signing (not set up yet)

Builds are unsigned, so Windows SmartScreen and macOS Gatekeeper warn users.
The release notes and the README explain how to open them anyway. To sign:

- **macOS:** an Apple Developer ID Application certificate. Add the repository
  secrets `APPLE_CERTIFICATE` (base64 `.p12`), `APPLE_CERTIFICATE_PASSWORD`,
  `APPLE_SIGNING_IDENTITY`, and for notarization `APPLE_ID`, `APPLE_PASSWORD`
  (an app-specific password) and `APPLE_TEAM_ID`. Then uncomment them in the
  `app` job of `release.yml`.
- **Windows:** an OV/EV code-signing certificate or a cloud signing service.
  Configure `bundle.windows.certificateThumbprint` (certificate imported in a
  prior step from `WINDOWS_CERTIFICATE` / `WINDOWS_CERTIFICATE_PASSWORD`) or
  `bundle.windows.signCommand` in `tauri.conf.json`.
- **CLI binaries:** need their own signing step in the `cli` job.

Signing does not change what Inkveil does; it only lets operating systems
verify who built the files.
