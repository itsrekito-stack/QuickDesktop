# QuickDesktop 0.1.2

A native desktop organizer for Windows x64. No installer, admin access, account or telemetry. Group backgrounds and headers are 80% transparent. Run QuickDesktop.exe and look for the first group on your desktop. The app is unsigned.

## Controls

- Drop files, folders or shortcuts from Explorer onto a group. Right-click for Add file or shortcut, Create group, Rename, Sort by name, icon sizes and light/dark theme.
- Double-click an item to open it. Ctrl-click to select several, then drag from a selected item into another group. Use the wheel to scroll.
- Click anywhere on the header to collapse or expand. Drag the header to move it. Resize from the bottom or right edge. Lock layout prevents accidental moves and resizes.
- Click the tray icon for group creation, collapse/expand all, visibility, Restore groups and Exit. If Win+D minimizes groups, use Restore groups.
- Remove from group and Delete group affect references only. To uninstall, exit and delete the executable. Settings and backup live in %LOCALAPPDATA%\QuickDesktop. Remove that folder separately to reset.

## Limits

A temporary wallpaper layer covers desktop icons under groups and the original .lnk and .url shortcuts assigned to groups. Remove from group, hide groups or exit to reveal them. Explorer still owns the items and can select them by keyboard. Matching relies on unique accessible names. Ambiguous names, custom shells and live wallpapers may give different results. Regular files stay visible. References do not track moved files. Dragging out to Explorer is unsupported.

Groups are non-topmost tool windows placed next to Explorer in the z-order. Windows can reorder or minimize them. See [integration notes](desktop.md). No guarantee yet for Explorer restarts, changing DPI, multiple monitors, fullscreen games or virtual desktops. Layout uses desktop coordinates. This release has no automatic sorting, startup registration, profiles, portals or updates.

## Build

On Windows with stable Rust, run cargo test --locked and cargo build --release --locked. Output is target/release/QuickDesktop.exe. Tags matching the package version (v0.1.2) trigger the x64 MSVC build, dependency audit and release.

## Design notes

[Roll-up headers](https://stardock.atlassian.net/wiki/spaces/SHC/pages/2814444059/Fences%2B6%2BUI%2BRollup) informed the primary gesture. [Nimi Places](https://mynimi.net/Projects/Nimi-Places/) and [Portals](https://portals-app.com/) illustrate folder-backed views. [Paddock](https://github.com/HappyDane/Paddock) describes the trade-off of moving desktop files. QuickDesktop instead stores virtual paths and leaves Explorer untouched. Independent Rust implementation using windows-sys. Win32 handles input and Shell drops. Double-buffered GDI draws on WM_PAINT with a bounded icon cache. [Direct2D](https://learn.microsoft.com/en-us/windows/win32/direct2d/comparing-direct2d-and-gdi) and DirectWrite remain options for future animation and typography.
