# Én, the eno.vn concierge

Én is the working name for a little blue bird. Two swept feathers, a raised ivory face and a honey-colored bill define the silhouette. The wings wave, cup a cheek or tuck under the bill to show what the guide is doing. The product still calls the assistant eno AI.

The model, expressions, lighting and motion controller are written in Blood. The browser displays pre-rendered poses using transparent sprite sheets and a small WebAssembly module. It never renders the solids on the visitor’s device.

## Build

Run this in a checkout with the app’s Bun dependencies installed and the Blood CLI on the path. The tested compiler is Blood 0.0.26, revision `9278c48e`. Its native and `wasm32-unknown-unknown` targets must both be available.

```sh
cd packages/eno-mascot
bun build.mjs
```

The script checks and tests the Blood package, compiles the controller to Wasm, runs the native renderer and uses Sharp to pack the pixels. Include these generated files when distributing a change. No Blood compiler is required on the web server.

| File | Use |
| --- | --- |
| `public/avatar/eno-mark.webp` | 64 px portrait with enlarged details for the 20–24 px search icon |
| `public/avatar/eno-still.webp` | 192 px full body for messages, reduced motion and animation fallback |
| `public/avatar/eno-walk.avif` | 128 px tiles for the 64 px phone and 72 px desktop launcher |
| `public/avatar/eno-voice.avif` | 256 px tiles for the voice window |
| `public/avatar/eno-motion.wasm` | Playback, travel and speech timing |
| `src/lib/concierge/mascot-assets.ts` | Content-stamped URLs shared by the UI |

## Change the character

- Edit `sculpt.blood` for the body, wings, feet, feather, expressions and pose angles. Each pose is a separate solid model.
- Edit `finish.blood` for the blue plumage, white face, eyes, blush, bill and lighting.
- Edit `render.blood` for orthographic projection, soft shadows and occlusion. Its output at `target/poses.rgba` holds 48 poses and a separate search portrait at slot 48. This file is temporary.
- Edit `motion.blood` for the pace, wave, blink, listening, thinking and bill movement. It has no browser imports.

The walk sheet holds frames 0–23. The voice sheet holds 0–11 followed by 36–47. Each row has six cells. Poses 24–35 are the walk to the right: modeled, but not packed, since the site only walks in from the right edge. The packer extends edge colors into clear texels to keep outlines clean on both light and dark backgrounds. A controller result packs the frame in the low byte, the delay in milliseconds in bits 8–23 and the horizontal offset in the high byte. A zero delay ends the outing. The site walks at most 96 px (`mascot-helper-body.tsx`); the controller allows 140.

## Static illustrations

Run `bun packages/eno-mascot/illustrations.mjs` at the repository root to regenerate the nine scenes under `public/mascots/` and the shared `MASCOTS_V` cache stamp. This build needs Bun, Sharp and the native Blood target. It leaves the walking and voice sprites alone. If you edit the shared character, run both build scripts.

| Scene | Meaning |
| --- | --- |
| wave | Welcome a seller to an empty listings dashboard |
| saved | Hug a heart in the saved list |
| help | Carry a lifebuoy on the disputes page |
| key | Hold a key with a house detail, reserved for future use |
| search | Look through a magnifier in empty searches and missing listings |
| profile | Show a profile card during onboarding |
| chat | Invite conversation in the inbox |
| success | Celebrate a successful post, sale or availability update |
| cookie | Hold a biscuit in the expanded cookie settings |

`art.blood` is the native entry point. `illustrations.blood` poses the same solids as the concierge and draws the body and foreground wings at twice the design size. `props.mjs` supplies the art between those layers. Keep their scene order aligned. The 512-unit square leaves space under the feet for the negative margins on Saved and Messages. Keep the contact line near y=417.

`ArtImage` selects one AVIF or WebP file. The square wrapper holds the caller's sizing and keeps the picture's source from adding a flex gap. The static component adds no animation or interaction. The tiny outline SVGs are for older cached HTML that still uses a CSS mask. Their filenames must keep working.

Verify the files and the version stamp with `bun test --parallel src/components/marketplace/mascot.test.ts src/lib/asset-stamps.test.ts src/components/marketplace/disputes-panel.test.tsx`. Check both themes at 80, 160 and 240 CSS pixels.

## Browser behavior

`src/components/concierge/mascot-helper.tsx` is mounted once beside the concierge host. It is a timer until the page has settled, then loads `mascot-helper-body.tsx`: the bird, its ✕ and its speech bubble. The first visible step is due 3.2 seconds after the page opened. Without the walk sheet and controller by 4.6 seconds, with reduced motion or with Save-Data the still simply appears. It walks in from the right screen edge to the bottom right corner, waves, and stays through scrolling and client navigations. It stands on the phone's tab bar, on a page's own bottom bar and on the cookie card. It steps aside only under an open popup, the keyboard and the talk window, and is not on the admin, the classroom or the concierge frame. The ✕ closes it for the visit (`mascot-visit.ts`).

`mascot-lines.ts` decides which line the bubble shows. The clips in `public/avatar/voice/` are made by `scripts/mascot-voice-clips.mjs` and play only as the answer to a tap. A tap uses the existing `askForHelp` action; signed out it offers the site's own sign-in. The microphone stays off until Start in the talk window. Only the guide's playback level drives the mouth there.

The decoded sheet sits inside the cropped portrait and a CSS transform moves it behind the crop. A compositor hint lasts only for a burst of motion. No timer runs at rest. The still, search portrait, walk and Wasm total 54,698 bytes before HTTP compression; the voice sheet (107,802 bytes) loads in the talk window and when a clip plays. Keep these costs visible in `src/lib/concierge/mascot-assets.test.ts`.

## Verify

From the repository root run the focused tests and the type checker.

```sh
bun test --parallel src/lib/concierge/ src/components/concierge/ src/components/marketplace/back-to-top.test.tsx src/components/marketplace/ai-concierge.test.tsx
bun run typecheck
```

In a local marketplace preview check a returning visitor, a first visit with the cookie banner, the English and Vietnamese feeds, a narrow window and a keyboard-only tap. Confirm the launcher disappears under dialogs and the voice window. With the voice window open, rotate and zoom the phone. Check that Start and Close fit next to a notch and the keyboard. Verify Start, mute, typing instead and the no-microphone path with a test account or local audio fixtures.
