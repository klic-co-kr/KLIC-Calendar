# Purpose: Explain the renderer-side source layout for the PlanB Calendar Electron app.

# Renderer folder guide

## What belongs here
- DC renderer entry files loaded directly by Electron `loadFile`
- Renderer-only helper scripts used by those DC entry files
- Fonts and image assets referenced by renderer HTML

## Current structure
- `app.dc.html` — primary PlanB Calendar DCLogic renderer entrypoint
- `support.js` — custom DC runtime/loader
- `DC_RUNTIME_RULES.md` — canonical maintenance rules for DC runtime semantics, browser load order, and update-history requirements
- `toast.html` — toast/notification renderer
- `widget.html` — widget renderer
- `app/planb-core.js` — base extracted constants and foundational pure helpers for `app.dc.html`
- `app/planb-core-create.js` — create-modal helper extension loaded after `planb-core.js`
- `app/planb-core-settings.js` — settings/account/widget helper extension loaded after the base/create helpers
- `app/planb-core-panels.js` — panel-oriented helper extension loaded after the base/create/settings helpers
- `app/planb-render-helpers.js` — extracted Component prototype calculation/helper cluster registered before `app.dc.html` render execution
- `app/planb-render-view-helpers.js` — extracted Component prototype view-helper cluster registered before `app.dc.html` render execution
- `app/planb-render-layout-helpers.js` — extracted Component prototype calendar layout helper cluster registered before `app.dc.html` render execution
- `fonts/` — bundled Pretendard fonts
- `tray/` and image files — renderer UI assets

## Source-of-truth note
- `app.dc.html` remains the primary source file under active refactoring.
- `DC_RUNTIME_RULES.md` is the canonical rulebook for `support.js`, DC template semantics, browser load order, and required update-history entries.
- New helper modules for the main renderer should stay under `renderer/app/` unless a different boundary is documented.

## What should not be added here
- packaged build outputs
- real credential files
- temporary scratch copies like `app-final.html`
