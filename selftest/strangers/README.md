The programs were written by fresh coding agents who had the guide and nothing else, not the source and not our own plugins.
Here they do the work in the place of ours, which are not even there: the tests run a copy of EveryTest without them.
`git.go`, `gherkin.pl` and `shell.go` do what no plugin of ours does, and `agent.py` has an agent that is no model. The programs in Go are built by the tests.

They stay as they were written, so that they also show whether a plugin from then goes on working. Only `browser` was told
where Chrome is on Linux, as it was written on a Mac. `sign-in-page.rb`, `ci-service.rb`, `other-machine.py`, `rack.py` and
`mender.py` are what those agents tried their plugins with.
