/**
 * What's new in each release, newest first. It is shown once, on the first start after an update.
 * To add a release, put a new entry at the top: a few short items in plain words.
 */
export interface Release {
  version: string;
  items: { title: string; text: string }[];
}

export const RELEASES: Release[] = [
  {
    version: "1.2.38",
    items: [
      {
        title: "Moving overlay pictures",
        text: "The picture on your recordings (Settings > Recording) can now be an animated GIF, WebP or APNG. It plays in your clips.",
      },
      {
        title: "Replace the original when trimming",
        text: "In the clip viewer, Replace original cuts the clip's own file down to your selection. The full original goes to the Recycle Bin, and the name, favorite, collections and game stay.",
      },
      {
        title: "This window",
        text: "It shows up once after each update. You can open it again from Settings > About.",
      },
    ],
  },
  {
    version: "1.2.37",
    items: [
      {
        title: "GIFs in the editor",
        text: "Add animated pictures with the Picture button, the Images tab, the P key, or by dropping them from Explorer. Move and resize them right on the preview.",
      },
      {
        title: "Easier browsing",
        text: "Group clips by day or by game, pick the thumbnail size, and hover over a clip to scrub through it.",
      },
      {
        title: "Quicker editing",
        text: "Drop files from Explorer into the editor, and right-click timeline items to split, duplicate, mute and more.",
      },
    ],
  },
];

/** Settings from before "What's new" existed have no version; they came from this one or older. */
const BEFORE = "1.2.36";

/** Compares "1.2.38" style versions: below 0 when a is older, above 0 when newer. */
export function compareVersions(a: string, b: string): number {
  const pa = a.split(/[.-]/).map((p) => Number.parseInt(p, 10) || 0);
  const pb = b.split(/[.-]/).map((p) => Number.parseInt(p, 10) || 0);
  for (let i = 0; i < Math.max(pa.length, pb.length); i++) {
    const d = (pa[i] ?? 0) - (pb[i] ?? 0);
    if (d !== 0) return d;
  }
  return 0;
}

/** The releases someone who last saw `seen` has not seen yet, up to the running `current` one. */
export function unseen(seen: string, current: string): Release[] {
  const from = seen.trim() || BEFORE;
  return RELEASES.filter((r) => compareVersions(r.version, from) > 0 && compareVersions(r.version, current) <= 0);
}

/** Releases up to the running one, for opening the window by hand. */
export function upTo(current: string): Release[] {
  return RELEASES.filter((r) => compareVersions(r.version, current) <= 0);
}
