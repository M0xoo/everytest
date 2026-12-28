#!/bin/sh
# Protects the repository: the rules for main in rulesets/main.json, and what GitHub offers against leaked secrets and
# known holes. Safe to run again: it sets the same things to the same values, so change the rules in the file and not on
# GitHub. For a new repository, push main first: afterwards the rules only let pull requests in.
# Needs `gh`, signed in as an admin.
# usage: .github/protect.sh [owner/name]
set -u
here=$(cd "$(dirname "$0")" && pwd)
repository=${1:-$(gh repo view --json nameWithOwner --jq .nameWithOwner)} || exit 1
visibility=$(gh api "repos/$repository" --jq .visibility) || exit 1
echo "$repository is $visibility"
if [ "$(gh api "repos/$repository" --jq .default_branch)" != main ] || ! gh api --silent "repos/$repository/branches/main" 2> /dev/null; then
  echo "It has no main as its default branch yet: push main first, then run this again." >&2
  exit 1
fi
missing=0

# apply <what it is> <arguments of gh api>...
apply() {
  what=$1
  shift
  if answer=$(gh api --silent "$@" 2>&1); then
    echo "  on       $what"
  else
    missing=$((missing + 1))
    echo "  NOT ON   $what"
    echo "           $(echo "$answer" | grep '^gh: ' | head -n 1)"
  fi
}

apply "squash merging only, and merged branches are deleted" --method PATCH "repos/$repository" \
  -F allow_squash_merge=true -F allow_merge_commit=false -F allow_rebase_merge=false -F delete_branch_on_merge=true

if rulesets=$(gh api "repos/$repository/rulesets" --jq '.[] | select(.name == "main" and .source_type == "Repository") | .id' 2>&1); then
  if [ -n "$rulesets" ]; then
    apply "rules for main (updated)" --method PUT "repos/$repository/rulesets/$rulesets" --input "$here/rulesets/main.json"
  else
    apply "rules for main" --method POST "repos/$repository/rulesets" --input "$here/rulesets/main.json"
  fi
else
  missing=$((missing + 1))
  echo "  NOT ON   rules for main"
  echo "           $(echo "$rulesets" | grep '^gh: ' | head -n 1)"
fi

apply "secret scanning" --method PATCH "repos/$repository" \
  -f 'security_and_analysis[secret_scanning][status]=enabled'
apply "push protection: a push with a secret is refused" --method PATCH "repos/$repository" \
  -f 'security_and_analysis[secret_scanning_push_protection][status]=enabled'
apply "private vulnerability reporting" --method PUT "repos/$repository/private-vulnerability-reporting"
apply "Dependabot alerts" --method PUT "repos/$repository/vulnerability-alerts"
apply "read-only token for workflows, which cannot approve pull requests" \
  --method PUT "repos/$repository/actions/permissions/workflow" \
  -f default_workflow_permissions=read -F can_approve_pull_request_reviews=false
apply "a maintainer allows the workflows of every outside contributor" \
  --method PUT "repos/$repository/actions/permissions/fork-pr-contributor-approval" \
  -f approval_policy=all_external_contributors

allowed=$(gh api "repos/$repository/actions/permissions" --jq .allowed_actions)
apply "workflows may only use actions pinned by commit" --method PUT "repos/$repository/actions/permissions" \
  -F enabled=true -f allowed_actions="$allowed" -F sha_pinning_required=true

if [ "$missing" -gt 0 ]; then
  echo "$missing not applied."
  [ "$visibility" = public ] || echo "GitHub offers some of these only for public repositories, or with a paid plan. Run this again once it is public."
  exit 1
fi
echo "All applied. main now needs these checks to pass: if GitHub does not start them, nothing can be merged until it does."
