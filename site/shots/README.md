# Pictures of the real product

The front page and the guides of Studio, the profiler and Teams show these. They are taken on GitHub's machines, of a made-up shop, and never drawn.

`<name>-light.webp` and `<name>-dark.webp` are 2560 × 1600 pixels, `<name>-phone-light.webp` and `<name>-phone-dark.webp` 780 × 1040. Each picture needs all four.
The workflow "Pictures for the site" takes them: choose `studio`, `profiler` or `teams`. Those of Teams come from a self-test, `selftest/pages/tinmug.spec.ts`. `services` makes the texts `site/plugins/<service>.txt`, what EveryTest prints when a check of a service fails: copy them as they are. Studio's window is never as narrow as a phone, so the phone ones are cut out of a larger one:

```sh
ffmpeg -i studio-narrow-light.png -vf crop=780:1040:1020:0 studio-stopped-phone-light.png
ffmpeg -i studio-runs-light.png -vf crop=780:1040:0:560 studio-runs-phone-light.png
```

To renew them, put the PNG files of a run into a folder and convert them, which needs `cwebp`:

```sh
node site/shots/convert.mjs path/to/the/folder
```

`site/src/features.json` says which features the site shows. The build stops if a picture is missing for what is shown.
`SITE_SHOW=studio,earlier-runs,profiler,teams node site/build.mjs --serve` shows them all, with an empty frame for a picture that is missing.
