# Evidence, tested with EveryTest itself

Runs a small test in a browser and one in a terminal, and has a browser decode the pictures and videos they leave. `report.spec.ts` opens the page of `--reporter=html` and uses it.
Playwright's command line and its trace viewer read a trace. They come with `npm install` in `compat/playwright/conformance`.

```sh
cd selftest/evidence
EVERYTEST_UNDER_TEST=/path/to/the/new/everytest everytest check
```

The `everytest` that runs this is a build that is known to work. The one that is tested only comes from the variable.
