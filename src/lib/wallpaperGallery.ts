// The Zima wallpaper collection: finished pictures (design/wallpapers), next to the designs drawn in the theme's
// colours (zimaWallpapers.ts). Previews ship in public/wallpapers; the backend downloads the full picture once, when it
// is chosen (src-tauri/src/gallery.rs). Written by design/wallpapers/publish.py.

import list from "./wallpaperGallery.json" with { type: "json" };

export interface GalleryPicture {
  id: string;
  series: string;
  /** Names are names: shown as they are in every language. */
  name: string;
  sha256: string;
}

/** How a picture is stored in settings.zimaWallpaper, apart from the drawn designs' plain names. */
export type GallerySetting = `picture:${string}`;

export const GALLERY: GalleryPicture[] = list;
export const GALLERY_SERIES: string[] = [...new Set(GALLERY.map((p) => p.series))];

export const gallerySetting = (id: string): GallerySetting => `picture:${id}`;

/** The picture's id when the setting names one (known or not: the backend refuses an unknown one with a message). */
export function galleryId(setting: string | undefined): string | null {
  return setting?.startsWith("picture:") ? setting.slice("picture:".length) : null;
}
