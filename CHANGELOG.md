# Changelog

All notable changes to Nazra are listed here, newest first.

## 0.7.0

- The top menu bar now works, with the freedesktop.org tools instead of
  Windows-only features:
  - **Print** uses CUPS (`lpstat -p` checks for a printer, `lp` prints). The
    option is disabled when no printer exists.
  - **File > Open With** lists the installed programs that declare the
    picture's MIME type in their `.desktop` files
    (`~/.local/share/applications`, `/usr/share/applications` and
    `$XDG_DATA_DIRS`). It only opens the picture with the program you pick;
    it never changes the default program.
  - **Open** in the menu bar opens a file chooser (Zenity, Yad or KDialog)
    so you can pick an image to show.
  - **E-mail** starts the desktop mail program with `xdg-email --attach`.
  - **File > Exit** closes the window.
- The **rotate** buttons at the bottom turn the picture 90° left or right.
  Each click rotates the real pixels; the next rotate starts from the result.
- The red **×** button now asks first: a centred notice with a red **Yes**
  and **Cancel**. Only **Yes** moves the picture to the trash.
- The **▶** button shows the picture full screen, without the toolbars, and
  Esc leaves full screen.
- Removed: **File > Save**, **File > Save As**, **File > Print**,
  **File > Properties**, **Choose default program** and the **Burn** menu.
  Print stays in the menu bar and image information stays on the **?** button.

## 0.6.0

- Touchpad support, following the usual conventions: a two-finger scroll
  moves a zoomed picture, and Ctrl + scroll zooms (this is also how many
  systems report a pinch). Pinch gestures are still handled on platforms that
  deliver them to applications.
- Zooming with the mouse wheel, Ctrl + scroll, a double-click and the `+` /
  `-` keys now keeps the point under the pointer in place.
- A zoomed picture can be moved by dragging it with the mouse; the cursor
  becomes a hand. The picture can no longer be dragged past its edges.
- Double-click (or double-tap on a touchpad) switches between fit and actual
  size. `0` fits the picture to the window.
- The "?" button now shows information about the current picture: name, type,
  size in pixels, file size, colors, modification date, the camera data stored
  in the file (EXIF) when there is any, and the folder. The panel follows you
  while you step through the folder.

## 0.5.0

- Keyboard navigation: the Left and Right arrow keys, `A` and `D`, and the vim
  motions `H` / `L` (and `K` / `J`) go to the previous and next image.
- Faster opening. Large images are shown from a small cached preview first,
  then replaced by the full image as soon as it has been decoded. Previews are
  kept in the program's cache directory (`~/.cache/nazra`), so a picture that
  was opened once appears immediately the next time.
- The previous and the next image are loaded in the background and kept in
  RAM (full size when it fits the memory budget, otherwise their preview), so
  stepping through a folder is instant. Nothing has to be computed again for
  pictures that already have a cached preview.
- Decoding no longer blocks the window, which now appears right away.
- The red close button moves the current image to the trash immediately and
  shows the next image.
- Zoom works like the Windows 7 photo viewer again: one magnifier button
  opens a vertical zoom slider.

## 0.4.0

- The previous and next buttons work.
- Zoom in and zoom out.

## 0.3.0

- Nazra appears in the "Open with" menu of file managers.

## 0.2.0

- Support for more image formats.

## 0.1.0

- First release.
