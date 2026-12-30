#!/bin/sh
# Sets EveryTest Cloud up in the AWS account that `aws` is signed in to. Once, by hand; again after a change of the .yml files.
# usage: AWS_REGION=… setup.sh <owner/repository>
set -eu
export AWS_PAGER='' AWS_DEFAULT_OUTPUT=text
: "${AWS_REGION:?which region}"
repository=${1:?which repository on GitHub may update it, such as acme/tests}
cd "$(dirname "$0")"
umask 077
work=$(mktemp -d)
trap 'stty echo 2>/dev/null || true; rm -rf "$work"' EXIT
trap 'exit 130' INT TERM
stack() {
  name=everytest-$1
  shift
  aws cloudformation deploy --no-fail-on-empty-changeset --stack-name "$name" --tags project=everytest "$@"
}
told() { aws cloudformation describe-stacks --stack-name "everytest-$1" --query "Stacks[0].Outputs[?OutputKey=='$2'].OutputValue"; }

# Newer repositories have their numbers in it, so that nobody can take over the name.
subject=$(gh api "repos/$repository/actions/oidc/customization/sub" --jq '.sub_claim_prefix // empty')
subject=${subject:-repo:$repository}
# An account has only one identity provider for GitHub. One that this script made stays with it.
provider=
if ! aws cloudformation describe-stack-resource --stack-name everytest-account --logical-resource-id GitHub >/dev/null 2>&1; then
  provider=$(aws iam list-open-id-connect-providers --query "OpenIDConnectProviderList[?ends_with(Arn, '/token.actions.githubusercontent.com')].Arn")
fi
echo 'What the copies share'
stack account --template-file account.yml --capabilities CAPABILITY_NAMED_IAM --parameter-overrides "Subject=$subject" "Provider=$provider"

# A server that is not there yet. deploy.yml puts the real one in.
printf '#!/bin/sh\nexit 1\n' >"$work/bootstrap"
chmod 755 "$work/bootstrap"
(cd "$work" && zip -q -X first.zip bootstrap)
builds=$(told account Builds)
aws s3 cp --only-show-errors "$work/first.zip" "s3://$builds/server/first.zip"

for copy in test live; do
  echo "The copy \"$copy\""
  # Parameters that are not named keep what they have.
  stack "$copy" --template-file copy.yml --capabilities CAPABILITY_IAM \
    --parameter-overrides "Copy=$copy" "Builds=$builds" First=server/first.zip
  address=$(told "$copy" Address | sed 's,/$,,')
  echo "  address:  $address"
  echo "  At GitHub it needs an OAuth app of its own, which comes back to $address/v1/signed-in/github"
  printf '  Client ID (Enter keeps what is there): '
  read -r id
  [ -n "$id" ] || continue
  printf '  Client secret (not shown): '
  stty -echo; read -r secret; stty echo; echo
  printf '  What its machines may cost in a month, in dollars: '
  read -r budget
  # shellcheck disable=SC2016 # it is JavaScript
  ID=$id SECRET=$secret BUDGET=$budget node -e '
    const { ID, SECRET, BUDGET } = process.env;
    console.log(JSON.stringify([`ClientId=${ID}`, `ClientSecret=${SECRET}`, `Budget=${BUDGET}`]));' >"$work/given.json"
  stack "$copy" --template-file copy.yml --capabilities CAPABILITY_IAM --parameter-overrides "file://$work/given.json"
  rm "$work/given.json"
done
cat <<END

Tell GitHub where it is, as the last step:
  gh secret set CLOUD_ACCOUNT --repo $repository     the number of the account, which stays out of the logs that way
  gh variable set CLOUD_REGION --repo $repository --body $AWS_REGION
Then push a tag, sign in to the test copy, make a team there and let the repository send to it: README.md has the commands.
END
