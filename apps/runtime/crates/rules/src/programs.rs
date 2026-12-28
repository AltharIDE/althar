//! What the rules know of programs by name: which options of a program take the next word, so `kubectl -n prod delete` is
//! read as a delete, not as a `prod`.

use crate::effort::Effort;
use crate::js;
use crate::shell::name_of;

/// What the JavaScript package managers' options that take a value share: any of npm's settings may be one.
const NPM: &str = "--registry --tag --access --otp --userconfig --globalconfig --loglevel --cache --scope --proxy \
    --https-proxy --noproxy --cafile --ca --cert --key --auth-type --script-shell --node-options --omit \
    --include --before --depth --location --fetch-retries --fetch-timeout --maxsockets --user-agent \
    --provenance-file --install-strategy --pack-destination --umask --message --preid --logs-dir \
    --prefix";

const CODE_HOST: &str = "-R --repo --hostname -H --header -b --body -F --body-file --field -t --title --subject \
    --match-head-commit -A --author-email -a --assignee -B --base -l --label -m --milestone --message -p \
    --project -r --reviewer --ref -T --template -n --name --notes -N --notes-file --notes-start-tag \
    --discussion-category --target -d --description -q --jq -X --method -f --raw-field --input --cache \
    --preview --sha --squash-message -s --source-branch --target-branch -i --related-issue \
    --assets-links -D --released-at --visibility --homepage --default-branch -e --env -o --org -u --user";

const FLY: &str = "-t --access-token -a --app -c --config -o --org -r --region";

const TERRAFORM: &str =
    "-chdir -var -var-file -target -replace -state -state-out -backup -lock-timeout -parallelism";

const SERVERLESS: &str =
    "-s --stage -r --region -c --config --aws-profile --org --app --service --param -p --package";

/// A program's options that take a value, which is then the next word where it isn't joined with `=`: those it takes before
/// its subcommand, and those of the subcommands the rules know, as most of these programs find a subcommand past either. An
/// option that isn't here is read as taking none.
fn options_with_value(program: &str) -> [&'static str; 2] {
    match program {
        "gh" | "glab" => [CODE_HOST, ""],
        "kubectl" => [
            "-n --namespace --context --cluster --user --kubeconfig --kuberc -s --server --token --username \
             --password --as --as-group --as-uid --as-user-extra --cache-dir --certificate-authority \
             --client-certificate --client-key --tls-server-name --request-timeout --profile --profile-output \
             --log-flush-frequency -v --v --vmodule -f --filename -k --kustomize -l --selector --field-selector \
             --grace-period --timeout -o --output --raw -c --container --field-manager -p --patch --patch-file \
             --type",
            "",
        ],
        "helm" => [
            "-n --namespace --kube-context --kubeconfig --kube-apiserver --kube-as-group --kube-as-user \
             --kube-ca-file --kube-tls-server-name --kube-token --burst-limit --qps --registry-config \
             --repository-cache --repository-config --content-cache --color --colour --description --timeout \
             --cascade -f --values --set --set-string --set-file --set-json --set-literal --version --repo \
             --username --password --history-max --post-renderer -o --output --ca-file --cert-file --key-file \
             --keyring --home --host --tiller-namespace --tiller-connection-timeout",
            "",
        ],
        "npm" => [
            NPM,
            "-w --workspace -C -m -L -c --call --package --replace-registry-host --tag-version-prefix",
        ],
        "pnpm" => [
            NPM,
            "-C --dir -F --filter --filter-prod --reporter --workspace-concurrency --store-dir \
             --virtual-store-dir --publish-branch",
        ],
        "yarn" => [
            NPM,
            "--cwd --cache-folder --global-folder --link-folder --modules-folder --mutex --network-concurrency \
             --network-timeout --preferred-cache-folder --use-yarnrc --new-version",
        ],
        "bun" => [
            NPM,
            "--cwd -r --preload --env-file -F --filter --backend --cache-dir --network-concurrency \
             --concurrent-scripts --linker",
        ],
        "cargo" => [
            "--config -Z -C --color --manifest-path --target-dir --target -p --package -F --features -j --jobs \
             --index --registry --token --lockfile-path --root --path --git --branch --rev --version",
            "",
        ],
        "gem" => [
            "--config-file -C -k --key --host --otp -p --http-proxy -v --version -i --install-dir -n --bindir -s \
             --source --attestation",
            "",
        ],
        "poetry" => [
            "-C --directory -P --project -r --repository -u --username -p --password --cert --client-cert \
             --dist-dir",
            "",
        ],
        "twine" => [
            "-r --repository --repository-url -u --username -p --password -c --comment --config-file --cert \
             --client-cert -i --identity --sign-with",
            "",
        ],
        "cdk" => [
            "-a --app -c --context -p --plugin --build -o --output -r --role-arn --toolkit-stack-name --profile \
             --proxy --ca-bundle-path --require-approval --concurrency --progress --change-set-name --parameters \
             --outputs-file -t --tags --method --region",
            "",
        ],
        "terraform" | "tofu" => [TERRAFORM, ""],
        "pulumi" => [
            "-C --cwd --color --profiling --tracing --otel-traces -v --verbose --memprofilerate -s --stack -m \
             --message -t --target -p --parallel --exclude --config-file -c --config --policy-pack \
             --policy-pack-config --replace --target-replace",
            "",
        ],
        "wrangler" => [
            "-c --config --cwd -e --env --env-file --name --profile --tag --message --var --compatibility-date \
             --assets --outdir",
            "",
        ],
        "vercel" => [
            "-A --local-config -Q --global-config -S --scope -T --team -t --token --cwd --api --project -e --env \
             -b --build-env -m --meta --regions -n --name --target",
            "",
        ],
        "netlify" => [
            "--auth --cwd --config --filter --http-proxy --http-proxy-agent --http-proxy-certificate-filename -s \
             --site --site-id -d --dir -m --message --alias --context --functions --team --timeout",
            "",
        ],
        "fly" | "flyctl" => [FLY, ""],
        "firebase" => [
            "-P --project --account -c --config --only --except -m --message --token",
            "",
        ],
        "serverless" | "sls" => [SERVERLESS, ""],
        "sam" => [
            "-t --template --template-file --stack-name --region --profile --config-file --config-env --s3-bucket \
             --s3-prefix --capabilities --parameter-overrides",
            "",
        ],
        _ => ["", ""],
    }
}

/// Whether a word is one of a program's options that take the next one as their value.
pub(crate) fn takes_value(program: &str, word: &str) -> bool {
    options_with_value(program)
        .iter()
        .flat_map(|options| options.split_ascii_whitespace())
        .any(|option| option == word)
}

/// What one more word a command could run counts for, in `effort`'s characters.
const CANDIDATE: usize = 64;

/// What a command could run of its program: its subcommand, and the word after that where a subcommand has its own (`fly
/// apps destroy`, `gh pr merge`), empty where there is none. A subcommand is the first word that isn't an option; and
/// while that word could be the value of the option before it, the next could be too: both are read, as either may be what
/// it runs. So may the word after cargo's toolchain (`cargo +nightly publish`).
pub(crate) fn subcommands_of<'a>(
    command: &'a [String],
    effort: &Effort,
) -> Vec<(&'a str, &'a str)> {
    let program = name_of(js::word(command, 0));
    // The words from one on that could be the next the program reads, and where each stands.
    let from = |start: usize| {
        let mut found: Vec<(usize, &'a str)> = Vec::new();
        let mut before = js::word(command, start.saturating_sub(1));
        for (at, word) in command.iter().enumerate().skip(start) {
            if !effort.spend(CANDIDATE) {
                break;
            }
            if !word.starts_with('-') {
                found.push((at, word));
                let toolchain = program == "cargo" && word.starts_with('+');
                if !takes_value(program, before) && !toolchain {
                    break;
                }
            }
            before = word;
        }
        found
    };
    from(1)
        .into_iter()
        .flat_map(|(at, subcommand)| {
            let next = from(at + 1);
            if next.is_empty() {
                return vec![(subcommand, "")];
            }
            next.into_iter()
                .map(|(_, after)| (subcommand, after))
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_may_be_a_value_as_either() {
        for (line, runs) in [
            ("kubectl", &[][..]),
            ("kubectl get pods", &[("get", "pods")]),
            (
                "kubectl -n prod delete pod",
                &[("prod", "delete"), ("delete", "pod")],
            ),
            ("kubectl --unheard-of delete", &[("delete", "")]),
            (
                "cargo +nightly publish",
                &[("+nightly", "publish"), ("publish", "")],
            ),
        ] {
            let words: Vec<String> = line.split(' ').map(str::to_owned).collect();
            assert_eq!(subcommands_of(&words, &Effort::default()), runs, "{line}");
        }
    }
}
