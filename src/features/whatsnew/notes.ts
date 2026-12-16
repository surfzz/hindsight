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
    version: "1.2.52",
    items: [
      {
        title: "A clearer capture card",
        text: "In Cutroom, the card on Home now shows the replay time in a tile that takes the colour of what is happening: your accent while the replay runs, red while you record. The game name stands out in the title, the replay length buttons are bigger, and the buffer shows as a stepped meter.",
      },
    ],
  },
  {
    version: "1.2.51",
    items: [
      {
        title: "Fullscreen controls and bigger clip viewer",
        text: "Fullscreen video now shows a seek bar, play and pause, skip buttons, volume and speed when you move the mouse, and hides them when you stop. Opening a clip in a maximized or large window now fills the screen instead of staying small.",
      },
    ],
  },
  {
    version: "1.2.50",
    items: [
      {
        title: "Softer Cutroom",
        text: "Cutroom has rounder corners on buttons, cards and panels, and the pages now sit in one rounded panel. While you record, the side bar shows a quiet dark tile with the time and a small red Stop, instead of a big red block.",
      },
    ],
  },
  {
    version: "1.2.49",
    items: [
      {
        title: "A better Cutroom",
        text: "The Cutroom layout got a clean-up. The side bar now has labels and big Save and Record buttons, Home shows a large replay or recording timer, and a thin status line along the bottom shows your capture settings and free space. An orange mark shows where you are. Classic stays the same.",
      },
    ],
  },
  {
    version: "1.2.48",
    items: [
      {
        title: "Two layouts",
        text: "The Layouts list now has Classic and Cutroom. If you were using one of the others, Hindsight is back in Classic with your own theme and accent colour.",
      },
    ],
  },
  {
    version: "1.2.47",
    items: [
      {
        title: "Pick a layout",
        text: "Settings has a new Layouts page. Besides Classic, there are seven other ways to lay out the window: Cutroom, Ember, Arena, Basecamp, Lobby, Contact Sheet and Reel. They move the page buttons to the side, the top or the bottom, and change fonts, corners and colours. Every page and setting stays the same.",
      },
      {
        title: "Your colours or the layout's",
        text: "Each layout comes with its own colours. Turn them off on the Layouts page to keep your theme and accent colour. Classic stays the default, so nothing changes unless you pick something else.",
      },
      {
        title: "The overlay stays the same",
        text: "The input overlay and Proof mode in your clips look exactly as before, whichever layout you use.",
      },
    ],
  },
  {
    version: "1.2.46",
    items: [
      {
        title: "A calmer, cleaner look",
        text: "No more glow under the main button or coloured haze behind the capture card. Status labels are in normal letters, and headings are a little lighter.",
      },
      {
        title: "Less motion, less work for your PC",
        text: "The pulsing rings and breathing dots are gone. Only the record light blinks, and only while you record.",
      },
      {
        title: "Small touches",
        text: "Numbers like \"Save last 60 s\" and storage use count to their new value, and pages fade in softly once when you open them.",
      },
      {
        title: "Tidier details",
        text: "Frame rates read \"60 fps\" everywhere, clips without a game show their kind as plain text, and Proof mode settings use plainer words.",
      },
    ],
  },
  {
    version: "1.2.45",
    items: [
      {
        title: "Livelier key chips in Proof mode",
        text: "Key chips now spring in with a small bounce and a quick flash of colour, flash again when you press the same key, and shrink away when they leave. Names stay easy to read in every corner, and the animation costs well under a millisecond per frame.",
      },
    ],
  },
  {
    version: "1.2.44",
    items: [
      {
        title: "Proof mode registers many keys at once",
        text: "Pressing or holding multiple keys together—both inside and outside the left-hand block—now shows every key by name without dropping chips or hiding the overlay. Up to 14 chips can show at once across two columns, and named keys are polled every 4 ms.",
      },
      {
        title: "Click-opened chat check is now optional",
        text: "Fast-typing detection (4 different outside keys in a quick row) is now an optional switch in Settings > Proof mode (off by default), so pressing many keys never hides gameplay. Opening chat with / or Enter still hides everything at once.",
      },
    ],
  },
  {
    version: "1.2.43",
    items: [
      {
        title: "Proof mode names every key",
        text: "Chips beside the overlay now show exactly which key you pressed: letters, 7 to 0, punctuation and Backspace too, named the way your keyboard layout types them. No more \"Other key\".",
      },
      {
        title: "Fewer false hides",
        text: "Gameplay presses like H then P no longer hide anything. In a chat you opened by clicking, keys hide once you press 4 different keys outside the block in a quick run, and any chips showing fade out. Opening the chat with / or Enter still hides everything at once.",
      },
    ],
  },
  {
    version: "1.2.42",
    items: [
      {
        title: "Proof mode shows the other keys too",
        text: "Keys outside the drawn block now pop up as small chips beside the overlay and fade a second after you let go: F keys, arrows, the number pad, right Shift, Ctrl and Alt, the side mouse buttons M4 and M5 and more, by name. Letters that could spell something only show as \"Other key\", never which one. Right-hand letters no longer hide everything on their own: keys hide once you open the chat with / or Enter, and typing in a chat you clicked open is noticed too.",
      },
    ],
  },
  {
    version: "1.2.41",
    items: [
      {
        title: "Proof mode",
        text: "For when someone says you cheat. Turn it on in Settings > Proof mode and your clips and recordings show every gameplay key, your clicks per second, your mouse movement and the date and time to a tenth of a second. Keys pause when the game isn't in front and hide while you type in chat, and nothing you press is saved. It's supporting evidence, not proof on its own. You can also give it a hotkey.",
      },
    ],
  },
  {
    version: "1.2.40",
    items: [
      {
        title: "LUTs",
        text: "Import the color looks people share as .cube, .3dl and other LUT files, and use them on clips in the editor (Look tab) or on a game in Settings > Game colors, where they go into your recordings. Pick how strong a look is, see it before and after, and rename or remove looks. Hindsight keeps its own copy, so moving the original file is fine.",
      },
    ],
  },
  {
    version: "1.2.39",
    items: [
      {
        title: "Strict keybinds",
        text: "A hotkey now only works when exactly its keys are held. Crouching on Ctrl while walking and pressing E no longer saves a clip by accident. Mouse buttons never get in the way. You can turn it off in Settings > Hotkeys.",
      },
    ],
  },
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
