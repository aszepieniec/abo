# Foundation: the log, and files abo writes

Swarm rounds 9–18 found 6–10 wrong or stuck results a round. Almost all of
them came from two choices: abo's journals were both its database and the
person's editing surface, owned line by line; and git's history was a second
place the books' state was read from. MODEL.md on this branch replaces both.
This file is the plan.

## Decisions

Decided by the user on 2026-12-13, then settled here; each the simplest choice that is exact.

1. **Ownership per file**: abo's files are the log, the opening, every file `render` writes, and all under `bills/`, `contracts/`, `invoices/` — a line has one owner only if its file has.
2. **A difference is mended one way**: abo writes the file again (`abo restore`, or the next change) — no state is read from those files, so nothing is lost.
3. **`abo.log` is the state**: `replay(log)`, the journals rendered from it — replay is guaranteed already (G-O8), so it needs no second format.
4. **Line**: seven tab-separated fields, date, name, email, gateway user, `before`, file, command — the command is the commit message's text, one string for G-O8 and replay.
5. **Append-only, hash-chained**: `before` is 16 hex digits of the SHA-256 of the line above — catches lines merged, moved, changed or taken out without reading git's history.
6. **Commands are logged resolved**: every default the CLI or a form read from the books or the day written out, so `command::ops` (the inverse of `command::argv`) replays the live state — G-O8 asks every part written out already; property `replay_gives_the_live_state`.
7. **Comment writers from the log line**; `; by:`/`; user:`/`; at:` leave `render` — the line already holds name, email, user and date.
8. **`refs/abo/last` stays, for a reset in books that are their own home alone**: there the log read must extend its log — a reset would give ids and invoice numbers again, and no commit HEAD holds tells it (round 19); a copy with a home has the home's last commit instead (24).
9. **Line and commit agree by construction**: both written from one value, checked by a property (`each_commit_holds_its_line`); at run time abo reads the message of the commits that changed the log, back to the last of abo's (22).
10. **Undo is the line `abo undo`**, replayed as `undo(after, before)`, so undo of undo is redo; other files as the commit before holds them; defined while HEAD appended the last line.
11. **`abo restore` writes abo's files from replay**, appends no line; `abo tidy` is retired in its favour (decided by the user).
12. **The hand journal `journal/hand.journal` is an inbox, not part of the books** (decided by the user): no journal includes it, no report reads it — so abo never writes it, and reports are abo's books alone.
13. **abo reads it alone (`hledger print -f journal/hand.journal`) and says, for each entry, the full command that books it**: `abo bill …` where it reads as a bill (as G-O13), else `abo post …`; the person runs it and deletes the entry — a full command line needs no new flag, so `post --from` is dropped.
14. **Duplicate check kept** (decided by the user): an entry abo's books already hold — same date, accounts and amounts — is said as booked, to delete from the file. Nothing about the hand journal is a problem of the books or holds anything up.
15. **Notes: kept by the person in the hand journal if they wish, read by no one**; `abo comment` stays on bills and invoices.
16. **Documents**: the command names the path, the file field the full hash of a document, PDF or opening — replay needs only the hash.
17. **Closed periods, prices, declarations: lines like any**, their conditions checked when made, not in replay; the hand journal declares nothing.
18. **Copies by fast-forward only**, held so by the home (24); P0–P4 and the `: abo-tree` message line go.
19. **Replay on every command**, lines applied unchecked and `check` once; past about a second, the state kept in `.abo/`, keyed by the log's hash.
20. **A logged command keeps its meaning in every later abo** — replaces `abo.toml`'s rules across versions, as `abo.toml` is no longer read.
21. **`abo upgrade`, once**: `opening.json` (old state rendered, writer lines in, notes out), first line `abo init --from=opening.json`; hand entries and notes to the hand journal; unsigned comments signed from history.
22. **The commits guard the log** (decided by the user, round 19): a commit of abo's is one whose message holds the command of its log's last line, and whose log holds its chain; restore's message holds that line too. The log read is that of the last commit of abo's from HEAD back, along first parents, so a hand change of the log is one in every copy, a clone's too; restore writes that log back whole, with the opening and documents its commit's tree holds, and cuts no line. No merge is read. Where no commit of abo's holds a log, HEAD's is read as it stands, and `abo restore` takes it as the books.
23. **Upgraded books are refused by the abo before the log**: abo.toml's first line, `log = "abo.log"`, a key that abo refuses, and with it every command.
24. **The books have one home** (decided by the user, round 20). The home of a copy is the upstream of its branch, where it has one; a copy with none is its own home. A change in a copy with a home is made on the home's last commit: abo fetches it, brings HEAD forward where it is behind, refuses where HEAD holds a commit the home does not or the home cannot be reached, and pushes its commit before it moves HEAD to it, so that a change is made once the home takes it. The home's hooks take a push only where it is a fast-forward adding no merge, its log extends the home's, and each commit it adds that changes abo's files is abo's. The home's log so only grows, and no number is given twice by two copies. A copy apart from its home is told to push, or to set its commits aside and take the home's, with each change of the books they hold said by what it did (MODEL.md §8).
25. **Two setups** (decided by the user, round 21): books that are their own home, set so by `abo.home=self` in git's configuration and changed on the one branch recorded, taking no push; and a clone of a bare home holding `refs/abo/home`, on the one branch the home holds. Every other setup is refused with its mend; losing an upstream never makes a copy its own home (MODEL.md §8).
26. **Every command is atomic, and pages read the home** (decided by the user, after round 23): a change is made at one instant, and a kill anywhere is ended by the next abo (MODEL.md §5); abo-web pulls before each read, pushes after each write, and off the books' branch serves them to look at alone (MODEL.md §8).

## Plan

The full suite, abo-web's included, passes at the end of each phase.

**Phase 1, the log beside the books (only adds).** `src/log.rs`: the line,
the chain, append, read. Every commit appends a line: `init` the first,
`undo` its own, `tidy` and `restore` none. `command::ops(argv, &Books, file,
writer) -> Vec<Op>`; `replay(log) -> Books`, in place, unchecked, `check`
once. New properties `commands_read_back_as_written`,
`each_commit_holds_its_line`, `the_log_replays_to_the_books` (replay equals
`read` of the files after every step of every plan), and
`replay_gives_the_live_state` (the log, replayed in fresh books on a later
day, gives the state each live run gave, CLI and forms alike). G-O8's `replayed` reads
`abo.log`. Replay timed on a 5 000-line log.

**Phase 2, the log is the state.** `Store::open` replays; abo's files
compared byte for byte with `render`; `abo restore` rewritten; `abo tidy`,
the offer gate, protected differences, notes and writer lines in journals
go. Hand journal: read alone, each entry offered its full command, the duplicate check. `abo
upgrade`: the old reader (`store/last.rs` and the parts of `text.rs` and
`store.rs` below) moves whole into `src/upgrade/`, called by upgrade alone.
abo-web switches in the same change; WORKFLOWS (A2, F2, F8), DESIGN and
README follow.

**Phase 3, removal, once the user's books and the abo.money deployment are upgraded** (decided by the user). `src/upgrade/`,
`from_history`, the `.abo/log.jsonl` reader and `lines_at`'s two-line
commands go; books with no log are refused, naming the release that
upgrades them.

## Code expected to go or be rewritten

- `src/store/last.rs`, all 1183 lines: to `upgrade/` (2), gone (3);
  replaced by about 100 lines of `log.rs` (chain, extends, write back).
- `src/cli/offers.rs`, all 483 lines (`gate`, `gated`, `runs`, `tried`,
  `tried_all`, `Ran`, `checked`, `unplaced`, `of_a_file`, `clause`): offers
  are fixed now, `abo restore` and `abo upgrade`, and run on readable books.
  `copy_books` moves to the tests using it; the calls go from `lib.rs:150`
  and `cli/run.rs`.
- `src/store.rs`, about half of 2488 lines. Deleted: `held_up`,
  `restore_mend`, `restore_at`, `broken_by_hand`, `taken_in`, `tidy`,
  `by_hand_first`, `waits`, `set_aside`, `read_otherwise`, `hledger_differs`,
  `read_files`, `shows`, `breaks`, `forward`, `forwards`, `rescues`,
  `unreadable_mend`, `endings_only`, `unlike`, `treed`, `named`, `abos`,
  `retreed`, `paths_tree`; `from_history` to `upgrade/`. Rewritten small:
  `open`, `restore`, `hand_edit` (a change not committed in abo's files),
  `mends` (its form half goes), `write_lines` (appends the line, stamps no
  writer), `undo`, `undo_refused`, `lines`/`lines_at` (read `abo.log`).
  `hledger_entries` to `src/hand.rs`, which reads the hand journal alone and
  writes each entry's command.
  Kept: `commit_as`, `recover`, `begin`, `end`, `converts`, `under_way`,
  `init` (writes the first line), `import`, `update`.
- `src/model/text.rs`, about 900 of 1656 lines: `parse_noting` (becomes
  canonical `parse`), `own_tags`, `unsigned`, `by_hand`, `roles`,
  `tag_form`, `hand_entries`, `comment_line`, `commented`, `hand_comments`,
  `json_hand`, `json_said`, `unasked`, `differs`, `at_defaults_dropped`,
  `place`, `derived`, `included`, `is_include`, `glob`, `read_year`,
  `toml_comment`, `comments_above`, and `read`/`read_with`'s problems of
  form. `render`/`entry` write no notes or writer lines; `parse` keeps
  `WRITER` for openings.
- `src/model/mod.rs`: `Notes`, `EntryNotes`, `Said`, `Decl`, `DeclNotes`,
  `Books::notes`; `Writer`'s refusals become tab and newline.
- `src/command.rs` gains `ops`; `src/cli/run.rs` loses `tidy`, changes
  `restore` and `check`, gains (then loses) `upgrade`. New: `src/log.rs`,
  `src/hand.rs`, `src/upgrade/` (phases 2–3).

## Tests expected to go, by family

- `tests/regressions.rs`, about 190 of 482 by name, some rewritten rather
  than deleted: hand edits inside abo's entries and restore by entry (~85);
  git's history — merge, rebase, reword, amend, squash, clone, reset, two
  lines (~34); form and `abo tidy` (~32); the offer gate (~26); notes and
  tags in comments (~24); writers read from history or the journal (~13);
  changes not committed (~19, rewritten for abo's files alone).
- `src/model/tests.rs`: `comments_are_kept_and_read_by_nothing` and
  `tidying_is_idempotent` go; `edits_are_noticed` rewritten;
  `a_comments_writer_reads_back_as_written` becomes
  `comments_are_signed_by_their_line`, `abo_toml_reads_across_versions`
  `old_logs_replay_as_made`.
- `src/cli_tests.rs`: `a_command_over_two_lines_is_read_whole` goes;
  `hand_edits_are_checked_and_tidied` becomes `…_restored`;
  `comments_are_signed_by_their_commit` rewritten; `offered` and
  `every_command_check_offers_runs` shrink to the fixed offers.
- `tests/fuzz/history.py`: its hand-edit cases go; it replays `abo.log`.
- New: `restoring_is_idempotent`, `a_broken_log_is_written_back`,
  `the_hand_journal_is_the_persons`, `hand_entries_are_offered_their_command`,
  `replay_gives_the_live_state`, `old_logs_replay_as_made` and upgrade
  fixtures (old books in; opening, hand journal and log out).

## abo-web

- `store::lines` reads the log; a line's "what" is `command::subject` of its
  operation in replay, as abo reads no commit message; its diff is that of
  its `git blame` commit.
- `Store::written` already reads `Comment::by`; only its origin changes, so
  G-N3's `wrote` and `may_uncomment` stay.
- Banner and `AmissKind`: "Not as abo writes them" and "Changed outside
  abo" become one case, abo's files differing, with **Write them again**
  (`/restore`, admin) in place of `/tidy`; hand-journal problems a line of
  their own: each entry's command, holding nothing up.
- `change_as`, `undo`, `undo_refused`, `update`, `import`, `init` keep
  their signatures; `tests/props.rs`'s `the_web_is_the_model` also checks
  one log line per change.

## Risks

- **A command's meaning is frozen**: a change to rounding, a default or N12
  silently changes every old log's state. Guard: fixture logs with their
  rendered files (`old_logs_replay_as_made`).
- **Commands must be logged resolved**: a default the CLI or a form reads
  from the books and does not write out — a template, a partner's address,
  a prompt's answer — makes replay drift. MODEL §5.4 makes it a rule; guard:
  `replay_gives_the_live_state` over CLI plans and web forms.
- **Cost**: `apply` clones `Books` per operation today, so replay is O(n²)
  unless applied in place; phase 1 measures before phase 2 relies on it.
- **The upgrade runs once on real books**: run on a copy first; the old
  reader stays until done.
- **An entry typed but not yet booked counts nowhere**: the person must run
  the offered command; `abo check` lists every such entry until then.
- **A home abo cannot reach as a path**, a bare repository on a server,
  holds its hooks only once `abo receive --install` runs there; until then
  it takes any push git takes. A hook runs the `abo` it names, or the one
  on the home's PATH.
- **`abo.log` matches common `*.log` ignore patterns**: abo adds it with
  `--force`, and a tracked file stays tracked.
- **Git still serves undo** for documents, PDFs and corporate files, read
  from HEAD's parent.
