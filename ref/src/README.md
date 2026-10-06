# Purpose: Explain the Electron main-process source folder for PlanB Calendar.

# src folder guide

## What belongs here
- Electron main-process entrypoints and preload bridges
- Provider integration modules used by the main process
- Widget-window orchestration and desktop notification plumbing

## Main files
- `main.js` — app bootstrap, runtime path setup, tray, notifications, IPC, and window lifecycle
- `preload.js` — main renderer preload bridge
- `toast-preload.js` — toast window preload bridge
- `google-calendar.js` — Google Calendar integration
- `ms-graph.js` — Microsoft Graph calendar integration
- `ics.js` — ICS subscription integration
- `kakao.js` — Kakao Local place search, geocoding, JS SDK key, and Kakao Mobility car directions
- `maptiles.js` — raster map tiles (CARTO Voyager default, MapTiler optional) with memory/disk cache
- `widgets.js` — detached widget-window management

## Source-of-truth
- Files here are the maintained Electron main-process/runtime source for the desktop app.
- Renderer UI structure lives under `../renderer/` and should not be duplicated here.

## What should not be added here
- Built artifacts
- Renderer templates/styles
- Secrets or local credential files
