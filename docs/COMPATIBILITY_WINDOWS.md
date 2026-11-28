# Windows Compatibility

These parts of the Windows backend differ from Chrome and Electron on Windows:

| Feature | Support |
|---|---|
| Mouse wheel | With the "one screen at a time" wheel setting, one notch scrolls a box to its end, where Chrome scrolls one page |
| Frames | Each frame draws the whole window again, also when only a small part changed, so small changes cost more GPU time than on macOS |
