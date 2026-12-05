# Credits

## Lucent

Zima Desktop started as a copy of [Lucent](https://github.com/Ayoub-Yone/Lucent) by Ayoub-Yone (MIT License),
imported at commit `9acc543` (just after v2.1.3). The dock, the liquid glass, the widgets, the Windows integration
and the release workflow come from Lucent; the first commit of this repository is that import, unchanged. Lucent's
copyright notice is kept in [LICENSE](LICENSE). Zima replaced the name, the logo and icons, the links and the
update channel.

## Orchard Core (concepts only)

Lucent's module vocabulary (kept in Zima) borrows ideas from [Orchard Core](https://github.com/OrchardCMS/OrchardCore),
the open-source .NET CMS by the .NET Foundation and contributors, licensed under the BSD 3-Clause License
([LICENSE.txt](https://github.com/OrchardCMS/OrchardCore/blob/main/LICENSE.txt)).

Ideas taken, re-implemented from scratch in TypeScript and Rust:

- **Modules you can switch on and off** (Orchard "features"): Settings › Modules hides a widget module from the
  dock and the picker without losing its place in the layout (`disabledModules`).
- **Recipes**: a JSON file that sets up a site in one step in Orchard; here a `.zima-recipe.json` holds a dock
  layout and its look (`src/lib/recipes.ts`), with three starter recipes and import / export.
- **Declared capabilities per module** (Orchard module manifests): each widget lists what it reads or changes on
  the PC (`capabilities` in `src/widgets/WidgetRegistry.ts`), shown as badges in Settings › Modules.

No Orchard Core source code, assets or text are included in Lucent or Zima.

## Libraries

Runtime dependencies keep their own licenses, listed in `package.json` and `src-tauri/Cargo.toml`
(Tauri, React, lucide-react, the `windows` crate, rusqlite, reqwest and the others).
