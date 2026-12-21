# QuickDesktop 0.1.10

A native desktop organizer for Windows x64. No installer, admin access, account or telemetry. Group backgrounds and headers are 80% transparent. Run QuickDesktop.exe and look for the first group on your desktop. The app is unsigned.

## Desktop menu and drag out

Run .\DesktopMenu.ps1 from the extracted portable directory to register the current-user desktop command. On Windows 11 choose Show more options → Создать группу QuickDesktop. Run .\DesktopMenu.ps1 -Remove before uninstalling. QuickDesktop.exe --create-group works both at startup and when already running.

Right-click a group for the Russian management menu. Drag .lnk and .url shortcuts onto the desktop to ungroup them. Desktop links are revealed in place and positioned through Explorer. Links from other directories are copied without overwriting existing files. Windows can snap or auto-arrange icons. Drops on other applications are ignored.

## Folder drops

Dropping ordinary files or shortcuts directly onto a real folder icon moves the files on disk. A shortcut moves without its target. Existing destination files are never overwritten. Directory moves are unsupported. Drop on empty space to add a virtual reference instead. Group creation and rename dialogs follow the selected theme.

## Experimental controls

Hover over a folder in QuickDesktop for 550 ms to preview up to five entries. This also works while dragging from a group. Right-click a group or the tray and use «Отменить перенос» to undo the last folder drop in this session. Ctrl+Z works while a group has focus. Undo checks file identity, size and modification time and refuses to overwrite an occupied location. It is not a backup.

## Grouping and alignment

Select desktop files or Ctrl-click items within a group, then press Ctrl+G to name a new group. No files are moved. Desktop registration follows foreground changes. A shortcut already reserved by another program may be unavailable. The group context menu also offers «В новую группу…».

Drag near another group or a screen edge to snap within 12 pixels. Neighboring groups keep an 8 pixel gap. Hold Shift to bypass, or toggle «Привязка к краям» in the tray. After a desktop marquee selection, the app requests deselection of grouped originals from Explorer.

## Controls

- Drop files, folders or shortcuts from Explorer onto a group. Right-click for Add file or shortcut, Create group, Rename, Sort by name, icon sizes and light/dark theme.
- Double-click an item to open it. Drag one icon onto another in the same group to swap them. A translucent icon follows the pointer across group boundaries. The destination is highlighted and the new order is saved. Ctrl-click to select several, then drag from a selected item into another group. Use the wheel to scroll.
- Right-click a group and toggle «Заголовок слева» for a vertical left header that opens to the right. Each group remembers this independently. Click anywhere on the header to collapse or expand. Drag the header to move it. Resize from the bottom or right edge. Lock layout prevents accidental moves and resizes.
- Click the tray icon for group creation, collapse/expand all, visibility, Restore groups and Exit. If Win+D minimizes groups, use Restore groups.
- Remove from group and Delete group affect references only. To uninstall, exit and delete the executable. Settings and backup live in %LOCALAPPDATA%\QuickDesktop. Remove that folder separately to reset.

## Shortcut icons

QuickDesktop draws shortcut icons without link arrows in groups. On the desktop a click-through layer repaints the shortcut corner using the original icon while the application runs. Exiting restores the default Windows display. Tested at 32 px with a solid background. Different DPI, live wallpapers or custom icon sizes may affect alignment.

## Limits

Groups render the tinted wallpaper and icons in a single surface. The wallpaper sample refreshes after dragging. A separate static layer covers original desktop files, folders and shortcuts assigned to groups. Remove from group, hide groups or exit to reveal them. Explorer still owns the items and can select them by keyboard. Matching relies on unique accessible names. Ambiguous names, custom shells and live wallpapers may give different results. Grouped desktop items can be dragged back without moving their files. Files outside desktop folders are never copied unless they are shortcuts. Shell thumbnails are loaded in the background with the original file icon as fallback. References do not track moved files. Dragging into Explorer folder windows is unsupported.

Groups are non-topmost tool windows placed next to Explorer in the z-order. Windows can reorder or minimize them. See [integration notes](desktop.md). No guarantee yet for Explorer restarts, changing DPI, multiple monitors, fullscreen games or virtual desktops. Layout uses desktop coordinates. This release has no automatic sorting, startup registration, profiles, portals or updates.

## Build

On Windows with stable Rust, run cargo test --locked and cargo build --release --locked. Output is target/release/QuickDesktop.exe. Tags matching the package version (v0.1.10) trigger the x64 MSVC build, dependency audit and release.

## Design notes

[Roll-up headers](https://stardock.atlassian.net/wiki/spaces/SHC/pages/2814444059/Fences%2B6%2BUI%2BRollup) informed the primary gesture. [Nimi Places](https://mynimi.net/Projects/Nimi-Places/) and [Portals](https://portals-app.com/) illustrate folder-backed views. [Paddock](https://github.com/HappyDane/Paddock) describes the trade-off of moving desktop files. QuickDesktop instead stores virtual paths and leaves Explorer untouched. Independent Rust implementation using windows-sys. Win32 handles input and Shell drops. Double-buffered GDI draws on WM_PAINT with a bounded icon cache. [Direct2D](https://learn.microsoft.com/en-us/windows/win32/direct2d/comparing-direct2d-and-gdi) and DirectWrite remain options for future animation and typography.
