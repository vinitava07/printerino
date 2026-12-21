# Printerino

> cansei do lightshot

A local screenshot editor for Windows 10 (1703 or newer), Windows 11, Linux (X11 and Wayland), and macOS.
Launch printerino.exe once. Printerino stays in the Windows system tray.
Press Print Screen or click the tray icon to capture, then drag to select a region.
Right-click the tray icon for Capture area or Quit Printerino. If the shortcut
is unavailable, close conflicting tools and use Retry Print Screen. Launching the
executable again requests a capture from the running instance.
Startup is off by default. Printerino captures only on request.
Click the overlapping pages icon to copy the image or the down-arrow icon to save a local image.
Both buttons export the screenshot even when text is selected. Release outside a button to cancel.
Ctrl+C copies the image when no text is selected, Ctrl+S opens Save As and Esc cancels the capture.
Cancelling the save dialog returns to the editor.

## Download and startup

Open [Windows build](https://github.com/vinitava07/printerino/actions/workflows/windows.yml),
select a successful run and download the versioned Windows x64 artifact under Artifacts.
Extract the ZIP to a permanent folder before launching printerino.exe.
The archive includes a SHA-256 checksum for the executable.

Windows builds use the Cargo major and minor versions and the workflow run
number as the patch version. Run 42 produces `1.0.42`. Its second attempt
produces `1.0.42+retry.2`. Local builds default to the Cargo version.

No installer is required. Right-click the tray icon and select **Start with Windows**
to launch Printerino in the background when you sign in to your Windows account.
Select it again to disable startup. This changes only the Printerino entry under
`HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run`.
To update, quit Printerino from the tray and open the new executable once
before your next sign-in. The old folder can be removed first. If startup was
enabled, Printerino updates its saved path even when the folder and executable
name both change. If startup was off, it stays off. Windows startup controls
in Task Manager remain separate. Disable startup before uninstalling permanently.

## Adjusting a selection

Choose Select (0) and drag inside the crop to move it. Drag outside to start a
new selection. Drag an edge or corner to resize. Annotations stay in place and are
clipped to the new bounds. Expand the crop to reveal them again. With the text
tool (T), drag the small blue handle above or beside a text box to move it.
Drag inside the text to select characters. Ctrl+Z undoes a move. The guides
only appear in the editor.

## Mouse pointer

The pointer starts OFF on every launch. Click the pointer icon next to Undo or press Ctrl+M to toggle it.
M also works outside text entry. The highlighted button means the option is on.
The preview, clipboard and PNG use the pointer shape and position at capture time.
Only the portion inside the selection appears. If Windows reports no visible cursor,
the status reads unavailable when enabled. The live editor cursor is never added.

## Annotation tools

Use 0 to select a new area (clears annotations), 1 for pencil, 2 for line,
3 for arrow, 4 for rectangle, 5 for ellipse and T or 6 for text.
Ctrl+Z undoes an annotation. Tab hides or shows the toolbar.

Click with the text tool to add or reopen a text box. Click the font name
to cycle through Lato, PT Serif and Space Mono. Use − and + for 8–144 px.
B, I and U toggle bold, italic and underline (Ctrl+B, Ctrl+I and Ctrl+U).
Windows synthesizes the styles. Color and style apply to the entire box.
Shift+Enter adds a line. Enter or OK confirms. Esc cancels the current edit.
Boxes stay editable during the current capture. Image files are flattened.

Drag or hold Shift with the arrow keys to select. Ctrl+Left/Right moves by word.
Ctrl+Shift+Left/Right selects words. Home and End navigate the line. Add Ctrl
to navigate the entire box. Ctrl+A selects all. Ctrl+Backspace/Delete removes
a word. Ctrl+C copies selected text or, without a text selection, copies the
screenshot and returns to the tray. Ctrl+X cuts and Ctrl+V pastes text.

## Privacy

The app keeps the capture in memory until you copy or save it. It has no upload
or telemetry features. Other apps can read the clipboard. For sensitive images,
use a local folder outside cloud sync and avoid clipboard synchronization.

## Linux and macOS

Linux and macOS share a pure-Rust editor core (`tiny-skia` + `ab_glyph`) with the same selection, annotation, text, and export features as Windows.

- **Linux (X11 and Wayland):**
  - On **X11**, Printerino captures the desktop and mouse pointer directly via `x11rb` (with XFixes).
  - On **Wayland**, Printerino uses the XDG Desktop Portal (`ashpd`) so your compositor prompts for capture permission. Global shortcuts are managed by your desktop environment; bind a system shortcut or click the tray icon (`ksni` StatusNotifierItem) to start a capture.
- **macOS:**
  - Printerino runs in the menu bar (`tray-icon`), registers `Cmd+Shift+6` as a global capture shortcut (`global-hotkey`), and captures the primary display via `xcap`.
  - macOS requires **Screen Recording** permission in System Settings on the first capture. Unsigned builds may need to be opened via Right-click → Open.

## Build and licensing

Install stable Rust with Cargo and a compatible Windows linker. Run compilar.cmd
or cargo build --release --locked. The icon needs windres.exe (GNU) or rc.exe (MSVC).
Quit the tray app before replacing the executable. The first build downloads dependencies.
Run cargo test to check selection, annotation, pointer and text behavior.
The script uses the local LLVM-MinGW tools when available.
The bundled fonts load privately in memory. Include fonts/*-OFL.txt with
redistributed builds. The original files come from the lato, ptserif and
spacemono directories at https://github.com/google/fonts/tree/main/ofl.
See dependencias.txt for the Windows Cargo dependency license inventory.


## Image quality

Choose PNG (default), JPEG, BMP or TIFF in the Save as type menu. If you type
an extension manually, that extension determines the encoder. PNG, BMP and TIFF
preserve the captured pixels. JPEG uses quality 98 and can soften fine edges.
For text and code, prefer PNG.

Copy sends the original crop dimensions and opaque RGBA pixels to arboard,
which publishes PNG and a Windows DIBV5 bitmap. The save format does not affect
Copy. Compare images at 100% zoom before judging detail. A destination app may
rescale a pasted image, display a reduced preview or recompress it on upload.

## License

Printerino is licensed under the [Apache License 2.0](LICENSE).
See [NOTICE](NOTICE) for original project attribution to vinitava07.
Bundled fonts and third-party dependencies retain their own licenses.
