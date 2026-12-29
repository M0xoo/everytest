# Pictures of the real product

The sections about Studio and Teams show these. They are taken on GitHub's machines, of a made-up shop, and never drawn.

`<name>-light.webp` and `<name>-dark.webp` are 2560 × 1600 pixels, `<name>-phone-light.webp` and `<name>-phone-dark.webp` 780 × 1400.
To renew them, put the PNG files of a run into a folder and convert them, which needs `cwebp`:

```sh
node site/shots/convert.mjs path/to/the/folder
```

`site/src/features.json` says which features the site shows. The build stops if a section that is shown has no picture.
`SITE_SHOW=studio,earlier-runs,teams node site/build.mjs --serve` shows them all, with an empty frame for a picture that is missing.
