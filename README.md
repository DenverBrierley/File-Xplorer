# File Xplorer

Run **File Xplorer.exe** on 64-bit Windows. It starts in your profile folder. Pass an absolute directory as the first argument to open another location. No installation or shell changes are required.

Double-click to open a folder or launch a file with its Windows association. Use Ctrl-click and Shift-click for multiple items. The column headings sort the list. Right-click for file actions. Share uses the Windows share panel for local files. Nearby sharing depends on Windows settings and compatible devices.

| Shortcut | Action |
| --- | --- |
| Ctrl+T / Ctrl+W | Duplicate or close a tab |
| Alt+Left / Right / Up | Back, forward or parent |
| Ctrl+L | Edit the folder path |
| Ctrl+F | Filter current folder by name |
| F5 / Ctrl+H | Refresh / toggle hidden items |
| Ctrl+N / F2 | New folder / rename |
| Ctrl+A | Select all visible entries |
| Ctrl+C / X / V | Copy, cut or paste inside File Xplorer |
| Delete | Ask to move the selection to the Recycle Bin |

## Transfer behaviour

Copy uses four background workers. Existing names stop the operation without overwriting the destination. Completed items stay in place on cancellation or failure. Cancellation takes effect between files. Reparse points, including junctions and many cloud placeholders, stop the transfer. Use copy for folders across drives. The app has an internal file clipboard. Copy path writes text to the Windows clipboard. Refresh with F5 after external changes.

## Building

Run `.\build.ps1` in PowerShell from this folder to run tests and build the executable. This workspace contains a local Rust GNU toolchain and LLVM linker under .build. The script supplies the linker settings needed for that combination. On a clean checkout install stable Rust for Windows MSVC and the Visual Studio C++ build tools with a Windows SDK, then run the same script. The standalone executable does not require the build tools.

## Tests

Run these commands from the project folder in PowerShell.

```powershell
.\build.ps1 -TestOnly
.\tests\publish.ps1
```

The first command runs the Rust tests without replacing the running executable. The MP4 test uses the generated 320 × 180 test pattern in `tests/sample.mp4` by default.

The second command requires Git and a built copy of File Xplorer. It checks the Windows executable header, checks which files enter a test commit, and pushes a branch and version tag to a temporary local Git repository. It leaves your branch, index and remotes unchanged. No GitHub login or upload is involved. To check a different build, pass `-Executable .\target\release\xplorer.exe`.

## Built-in viewer

Double-click a photo, song or video, or select one and press Enter. Use **Files** or Esc to return to the same folder. Page Up and Page Down browse files of the same media type in the current filtered list. Switching tabs closes the viewer. Use **Open externally** in the viewer or the right-click menu to use your Windows default app.

- **Photos** support JPEG, PNG, BMP, WebP, TIFF, GIF and ICO. Animated and multi-page files show one frame. Scroll to zoom, drag to pan, double-click to toggle zoom, press R to rotate the view, and use Left and Right to change photos. Rotation does not modify the original. Preview textures are limited to 4096 pixels per side or the device limit, whichever is smaller.
- **Music and video** use Windows Media Foundation. Format support depends on installed codecs. Space toggles playback, Left and Right seek five seconds, and M toggles mute. The timeline and volume sliders are below the media.

Close running copies before rebuilding. To substitute another video, set XPLORER_TEST_VIDEO to an absolute path to a 320 × 180 MP4 at least three seconds long before running build.ps1.

## Search

Ctrl+F focuses the search bar. The folder tag limits results to names in the current folder. Click its × to keep the query and search Everything across local drives, including removable drives. Click Everything to restore the folder filter. A blank global query waits for input. Right-click a match and choose Open file location to visit its parent folder.

Search runs in the background and matches names, including extensions, without case sensitivity. It respects Hidden items and skips inaccessible locations, mapped network drives and recursion through reparse points such as junctions.


## Pull requests

GitHub Actions runs **File Xplorer Windows tests** for pull requests targeting main and for merge queues. The check runs the Rust tests, builds the release binary and rehearses publishing locally. The main ruleset requires this check on an up-to-date branch.

Hosted runners use XPLORER_HEADLESS=1 to decode WAV and MP4 samples and verify seeking without an output device. Desktop runs also test real-time playback, pausing and video rendering through a Windows child window.
