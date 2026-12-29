#!/usr/bin/env bash
# Exercise the deletion block shipped to each runtime in an isolated repository.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
git init -q -b main "$scratch/repo"
cd "$scratch/repo"
git -c user.name=Test -c user.email=test@example.invalid commit -qm base --allow-empty
reviewed=$(git rev-parse HEAD)
later=$(git -c user.name=Test -c user.email=test@example.invalid commit-tree 'HEAD^{tree}' -p HEAD -m later)

for doc in "$root/.claude/commands/repo/branches.md" "$root/.agents/skills/repo-branches/SKILL.md"; do
    recipe=$(awk '/^Then delete the branches/{found=1} found && /^```bash$/{copy=1; next}
                  copy && /^```$/{exit} copy{print}' "$doc")
    [[ "$recipe" == *'<delete-flag>'* && "$recipe" == *'<branch-sha>'* ]]
    recipe=${recipe//<branch-sha>/$reviewed}
    recipe=${recipe//<delete-flag>/-D}
    branch=reviewed

    # On Git without configurable hooks every SAFE record must be kept.
    git branch "$branch" "$reviewed"
    if (git() { [[ " $* " != *' hook list '* ]] && command git "$@"; }; eval "$recipe"); then
        echo "Pruned without the transaction guard" >&2
        exit 1
    fi
    test "$(git rev-parse "refs/heads/$branch")" = "$reviewed"

    if git -c hook.probe.event=reference-transaction -c hook.probe.command=true \
        hook list reference-transaction 2>/dev/null | grep -Fxq probe; then
        # Move the branch just as the deletion starts, after any caller-side read.
        if (git() {
            if [[ " $* " == *' branch -D '* ]]; then
                command git update-ref "refs/heads/$branch" "$later" "$reviewed" || return 1
            fi
            command git "$@"
        }; eval "$recipe"); then
            echo "Pruned a newer commit" >&2
            exit 1
        fi
        test "$(git rev-parse "refs/heads/$branch")" = "$later"
        git update-ref "refs/heads/$branch" "$reviewed" "$later"
        git worktree add -q "$scratch/linked" "$branch"
        if (eval "$recipe"); then
            echo "Pruned a checked-out branch" >&2
            exit 1
        fi
        test "$(git -C "$scratch/linked" rev-parse HEAD)" = "$reviewed"
        git worktree remove "$scratch/linked"
        git pack-refs --all
        (eval "$recipe")
        if git show-ref --verify --quiet "refs/heads/$branch"; then exit 1; fi
    else
        if (eval "$recipe"); then
            echo "Pruned on a Git version without configurable hooks" >&2
            exit 1
        fi
        test "$(git rev-parse "refs/heads/$branch")" = "$reviewed"
        git branch -d "$branch"
    fi
done
echo 'Branch prune checks passed for both installed skills'
