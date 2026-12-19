# Changelog

All notable changes to Nazra are listed here, newest first.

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
