//! The command line as clap reads it: every command, its flags and their
//! help.

use super::arg::{Amount, Day, Days, Given, Line, Period, Rate, Text as _};
use crate::model;
use crate::questions;
use anyhow::Result;
use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "abo",
    version,
    about = "accountant back office",
    after_help = "abo commits every change it makes, and reads the books from its commits: a file of abo's edited by hand changes nothing they say. `abo check` notes it, and `abo restore`, or the next change, writes it again and keeps the edited one under .abo/aside/."
)]
pub(crate) struct Cli {
    /// Machine-readable output. This is the API schema.
    #[arg(long, global = true)]
    pub(crate) json: bool,
    /// Books repository. Defaults to the working directory or a parent of it.
    #[arg(long, global = true)]
    pub(crate) dir: Option<PathBuf>,
    /// Non-interactive: ask nothing. Each question takes what it offers, as a
    /// flag left out does, and a yes or no is no. Every command that asks
    /// takes it.
    #[arg(long, global = true)]
    pub(crate) ni: bool,
    /// Whether the command is one abo takes, its flags and all: read, and
    /// nothing done. For a program that runs abo's commands for a model, so
    /// that the model's slip never reaches the bookkeeper (DESIGN §5).
    #[arg(long, global = true, hide = true)]
    pub(crate) parse_only: bool,
    #[command(subcommand)]
    pub(crate) cmd: Cmd,
}

#[derive(Subcommand)]
pub(crate) enum PartnerCmd {
    /// Every partner: what they owe and are owed, and their agreements;
    /// employees and shareholders apart, under a heading each. The same as
    /// no subcommand. Former employees, those
    /// whose agreements have all ended, are counted, not listed.
    List {
        /// List former employees too, under a heading of their own.
        #[arg(long)]
        former: bool,
    },
    /// Add a partner. Without flags it asks for the name, then the address
    /// and the tax number, either of which may be left blank.
    Add {
        /// How commands name them: a-z, 0-9 and -, such as acme. It is not
        /// changed after: invoices and bills name it.
        id: String,
        #[command(flatten)]
        details: PartnerFlags,
        /// One the company employs: yes or no; alone, yes.
        #[arg(long, num_args = 0..=1, default_missing_value = "yes", value_name = "yes|no")]
        employee: Option<Given<String>>,
        /// One who holds shares in the company: yes or no; alone, yes.
        #[arg(long, num_args = 0..=1, default_missing_value = "yes", value_name = "yes|no")]
        shareholder: Option<Given<String>>,
    },
    /// Change a partner's details. Without flags it asks again, each answer
    /// on the line as it stands. No invoice changes: each keeps what it
    /// printed.
    Edit {
        id: String,
        #[command(flatten)]
        details: PartnerFlags,
        /// One the company employs: yes or no; alone, yes.
        #[arg(long, num_args = 0..=1, default_missing_value = "yes", value_name = "yes|no")]
        employee: Option<Given<String>>,
        /// One who holds shares in the company: yes or no; alone, yes.
        #[arg(long, num_args = 0..=1, default_missing_value = "yes", value_name = "yes|no")]
        shareholder: Option<Given<String>>,
    },
    /// Remove a partner nothing names: one added by mistake.
    Remove { id: String },
}

#[derive(clap::Args)]
pub(crate) struct PartnerFlags {
    /// Their name, as invoices print it.
    #[arg(long)]
    pub(crate) name: Option<Given<String>>,
    /// A line of their address. Repeatable; `--address ''` clears it.
    #[arg(long)]
    pub(crate) address: Vec<String>,
    /// Their tax number, as invoices print it; `--tax-id ''` clears it.
    #[arg(long)]
    pub(crate) tax_id: Option<Given<String>>,
}

#[derive(Subcommand)]
pub(crate) enum AgreementCmd {
    /// Every agreement: its status and parties. The same as no subcommand.
    /// Ended ones, terminated, subsumed or past their last day, are
    /// counted, not listed.
    List {
        /// List ended agreements too, under a heading of their own.
        #[arg(long)]
        ended: bool,
    },
    /// An agreement: its parties, status, versions with their invoice
    /// templates and documents, and the invoices issued under it.
    /// `abo file --for <agreement>/<n> --date <date> --issuer <issuer> <scan>`
    /// files a version's document.
    Show { id: String },
    /// Add an agreement with the partners party to it, and its first
    /// version.
    Add {
        /// How commands name it: a-z, 0-9 and -, such as acme-hosting.
        id: String,
        /// A party to it, by their id. Repeatable: one or more.
        #[arg(long = "partner", value_name = "PARTNER")]
        parties: Vec<String>,
        #[command(flatten)]
        version: VersionFlags,
        /// Its signed copy, a PDF, JPEG, PNG or WebP, filed with it under
        /// contracts/. Without one, `abo file --for <agreement>/<n> --date <date> --issuer <issuer> <scan>` files it later.
        #[arg(long, value_name = "FILE")]
        scan: Option<PathBuf>,
        /// The day the copy given with --scan was signed, which dates it;
        /// only with --scan. Without it, the copy is dated --from, and abo
        /// says so.
        #[arg(long, requires = "scan")]
        signed: Option<Given<Day>>,
        /// An agreement this one takes the place of: it ends, subsumed by
        /// this one, the day before this one takes effect.
        #[arg(long, value_name = "AGREEMENT")]
        replaces: Option<Given<String>>,
    },
    /// Add a version: changed terms, from a day. What is not given is kept
    /// from the version in force then. It takes effect after every invoice
    /// issued under the agreement.
    Amend {
        id: String,
        #[command(flatten)]
        version: VersionFlags,
        /// The new version has no invoice template.
        #[arg(long)]
        no_template: bool,
        /// Its signed copy, a PDF, JPEG, PNG or WebP, filed with it under
        /// contracts/. Without one, `abo file --for <agreement>/<n> --date <date> --issuer <issuer> <scan>` files it later.
        #[arg(long, value_name = "FILE")]
        scan: Option<PathBuf>,
        /// The day the copy given with --scan was signed, which dates it;
        /// only with --scan. Without it, the copy is dated --from, and abo
        /// says so.
        #[arg(long, requires = "scan")]
        signed: Option<Given<Day>>,
    },
    /// End an agreement early, by notice or a resignation: it stays
    /// active through its last day, and is kept as a record after. One
    /// whose own terms set its last day is amended instead, with --until.
    Terminate {
        id: String,
        /// Its last day. Defaults to today.
        #[arg(long, alias = "on")]
        until: Option<Given<Day>>,
    },
    /// End an agreement because another holds what it agreed from the day
    /// after: a framework contract, a renegotiation.
    Subsume {
        id: String,
        /// The agreement that holds it now.
        #[arg(long)]
        by: String,
        /// Its last day. Defaults to today.
        #[arg(long, alias = "on")]
        until: Option<Given<Day>>,
    },
    /// Remove an agreement nothing names but its own signed copies, which
    /// go with it: one added by mistake.
    Remove { id: String },
}

#[derive(clap::Args)]
pub(crate) struct VersionFlags {
    /// The day it takes effect: any day. Needed to add; to amend, the day
    /// the new terms begin.
    #[arg(long)]
    pub(crate) from: Option<Given<Day>>,
    /// Its last day, if its terms say it ends; `--until ''` amends it to
    /// end none.
    #[arg(long)]
    pub(crate) until: Option<Given<Day>>,
    /// A field of the invoice template, `name=value`: what an invoice
    /// issued under it starts from. Names: items, reference, note,
    /// currency, vat_rate, vat_reason, income and due_days. Again for the
    /// same name, another line of it, as items have; `name=` alone clears
    /// it.
    #[arg(long = "template", value_name = "NAME=VALUE")]
    pub(crate) template: Vec<String>,
    /// The invoice template, from an issued invoice, by its number: what it
    /// says, as `abo invoice --like <number>` takes it.
    #[arg(long, value_name = "INVOICE")]
    pub(crate) template_from: Option<Given<String>>,
}

#[derive(Subcommand)]
pub(crate) enum PaymentCmd {
    /// List the options in the order invoices print them. The same as no
    /// subcommand.
    List,
    /// Add an option, printed on invoices in the order of the ids. Without flags: a list of
    /// kinds, then the questions for the kind chosen.
    Add {
        /// How commands will name it, such as postfinance.
        id: Option<Given<String>>,
        #[command(flatten)]
        parts: OptionParts,
    },
    /// Change the option whose id is ID, or starts with it. Without flags: the
    /// questions again, each answer on the line as it stands.
    Edit {
        id: String,
        /// A new id.
        #[arg(long = "id")]
        new_id: Option<Given<String>>,
        #[command(flatten)]
        parts: OptionParts,
    },
    /// Remove the option whose id is ID, or starts with it.
    Remove { id: String },
}

/// The command line, with what clap cannot be told at compile time: init's
/// questions, listed from their one description, so the help cannot drift.
pub(crate) fn command() -> clap::Command {
    use clap::CommandFactory as _;
    Cli::command().mut_subcommand("init", |c| c.after_help(format!("Questions, in the order asked:\n{}", questions::outline(questions::INIT, &["name"]))))
}

/// `abo init`'s answers as flags, named as its questions' keys are.
#[derive(clap::Args)]
pub(crate) struct InitFlags {
    /// A line of the address. Repeatable.
    #[arg(long = "address")]
    pub(crate) address: Vec<String>,
    #[arg(long)]
    pub(crate) country: Option<String>,
    #[arg(long)]
    pub(crate) tax_id: Option<String>,
    #[arg(long)]
    pub(crate) currency: Option<String>,
    /// How VAT is accounted for. effective: VAT charged and paid is booked
    /// apart, as output and input VAT; flat: a flat rate of gross turnover
    /// is remitted; none: not VAT registered.
    #[arg(long = "vat")]
    pub(crate) method: Option<String>,
    /// Effective: the input VAT account.
    #[arg(long = "vat-input")]
    pub(crate) input: Option<String>,
    /// Effective: the output VAT account.
    #[arg(long = "vat-output")]
    pub(crate) output: Option<String>,
    /// Flat: the rate remitted on gross turnover, percent.
    #[arg(long)]
    pub(crate) flat_rate: Option<String>,
    /// Flat: the VAT account.
    #[arg(long)]
    pub(crate) flat_account: Option<String>,
    /// The VAT rate charged to customers, percent.
    #[arg(long)]
    pub(crate) sales_rate: Option<String>,
    #[arg(long)]
    pub(crate) git_name: Option<String>,
    #[arg(long)]
    pub(crate) git_email: Option<String>,
    /// A payment option, as a TOML inline table of its fields: `{ kind =
    /// "bank", iban = "CH93 0076 2011 6238 5295 7" }`. Repeatable. The
    /// fields are those of `abo payment-options add`: kind, id, label,
    /// holder, iban, bic, bank, network, wallet, details, account; bank and
    /// details take one line, or a list of them.
    #[arg(long = "payment")]
    pub(crate) payment: Vec<String>,
}

impl InitFlags {
    /// The answers given, or None if no flag was.
    pub(crate) fn answers(&self) -> Result<Option<questions::Answers>> {
        let one = [
            ("country", &self.country),
            ("tax_id", &self.tax_id),
            ("currency", &self.currency),
            ("method", &self.method),
            ("input", &self.input),
            ("output", &self.output),
            ("flat_rate", &self.flat_rate),
            ("flat_account", &self.flat_account),
            ("sales_rate", &self.sales_rate),
            ("git_name", &self.git_name),
            ("git_email", &self.git_email),
        ];
        let mut a: questions::Answers = one.into_iter().filter_map(|(k, v)| Some((k.to_string(), v.clone()?))).collect();
        if !self.address.is_empty() {
            a.insert("address".into(), self.address.join("\n"));
        }
        for (i, p) in self.payment.iter().enumerate() {
            a.extend(payment_flag(p, &format!("p{i}."))?);
        }
        Ok((!a.is_empty()).then_some(a))
    }
}

#[derive(clap::Args)]
pub(crate) struct OptionParts {
    /// bank, cash or crypto. Adding, it defaults to bank. Changed, the
    /// fields of the old kind go.
    #[arg(long, value_parser = questions::KINDS)]
    pub(crate) kind: Option<String>,
    /// What invoices call it, such as "PostFinance bank account".
    #[arg(long)]
    pub(crate) label: Option<Given<String>>,
    /// Bank: the account holder.
    #[arg(long)]
    pub(crate) holder: Option<Given<String>>,
    /// Bank: its check digits are checked.
    #[arg(long)]
    pub(crate) iban: Option<Given<String>>,
    /// Bank.
    #[arg(long)]
    pub(crate) bic: Option<Given<String>>,
    /// Bank: a line of the bank's name and address. Repeatable.
    #[arg(long = "bank")]
    pub(crate) bank: Vec<String>,
    /// Crypto: Bitcoin, Ethereum, Lightning.
    #[arg(long)]
    pub(crate) network: Option<Given<String>>,
    /// Crypto: the wallet's address.
    #[arg(long = "wallet", alias = "address")]
    pub(crate) address: Option<Given<String>>,
    /// A further line invoices print, such as an account number or where to
    /// pay cash. Repeatable.
    #[arg(long = "details", alias = "detail")]
    pub(crate) details: Vec<String>,
    /// The account money paid this way arrives in, an asset; declared along
    /// with the option if it is not yet. Adding, it defaults to Assets:Bank,
    /// Assets:Cash or Assets:Crypto by kind.
    #[arg(long)]
    pub(crate) account: Option<Given<String>>,
}

impl OptionParts {
    pub(crate) fn given(&self) -> bool {
        let one = [&self.label, &self.holder, &self.iban, &self.bic, &self.network, &self.address, &self.account];
        self.kind.is_some() || one.iter().any(|v| v.is_some()) || !self.bank.is_empty() || !self.details.is_empty()
    }

    /// The flags as answers to the option's questions, by their keys.
    pub(crate) fn answers(&self) -> questions::Answers {
        let mut a = questions::Answers::new();
        let one = [("label", &self.label), ("holder", &self.holder), ("iban", &self.iban), ("bic", &self.bic), ("network", &self.network), ("address", &self.address), ("account", &self.account)];
        for (k, v) in one.into_iter().filter_map(|(k, v)| Some((k, v.clone().text()?))).chain(self.kind.clone().map(|v| ("kind", v))) {
            a.insert(k.into(), v);
        }
        for (k, v) in [("bank", &self.bank), ("details", &self.details)] {
            if !v.is_empty() {
                a.insert(k.into(), v.join("\n"));
            }
        }
        a
    }

    /// What the flags give an option, as the model takes it.
    pub(crate) fn change(self) -> model::OptionChange {
        let lines = |v: Vec<String>| (!v.is_empty()).then(|| v.join("\n"));
        model::OptionChange {
            kind: self.kind.as_deref().and_then(questions::kind),
            label: self.label.text(),
            holder: self.holder.text(),
            iban: self.iban.text(),
            bic: self.bic.text(),
            bank: lines(self.bank),
            network: self.network.text(),
            address: self.address.text(),
            details: lines(self.details),
            account: self.account.text(),
        }
    }
}

#[derive(Subcommand)]
pub(crate) enum ConfigCmd {
    /// Every key and its value. The same as no subcommand.
    List,
    /// One key's value.
    Get { key: String },
    /// Set a key: a table's keys together as `{ name = value, ... }`, a
    /// whole number where the key takes one, else text. To close a period,
    /// so that nothing dated on or before it changes:
    /// `abo config set company.closed_through 2026-06-30`.
    Set {
        /// Closes the books through a day after today, when nothing dated
        /// up to it, today's entries included, can be booked any more.
        #[arg(long)]
        after_today: bool,
        key: String,
        #[arg(allow_hyphen_values = true)]
        value: String,
    },
    /// Take a key out.
    Unset { key: String },
}

#[derive(Subcommand)]
pub(crate) enum CorporateCmd {
    /// The tree: each directory, and each file with its size. The same as
    /// no subcommand.
    List,
    /// Put files into a directory, each under its own name, the directory
    /// made if it is not there: `abo corporate add articles.pdf corporate/statutes`.
    /// A name taken, or another but for case, is refused, never written over.
    Add {
        /// Files, wherever they are.
        #[arg(required = true, num_args = 1..)]
        files: Vec<PathBuf>,
        /// Where they go: a path in the books, beginning with corporate/, as
        /// corporate/statutes, wherever abo is run.
        directory: String,
    },
    /// Make a directory: `abo corporate mkdir corporate/minutes`.
    Mkdir {
        /// A path in the books, beginning with corporate/.
        directory: String,
    },
    /// Move files or directories, with all they hold, into a directory, or
    /// rename one, as one change: `abo corporate mv corporate/minutes/2025.pdf corporate/archive/`.
    Mv {
        /// What is moved: paths in the books, beginning with corporate/.
        #[arg(required = true, num_args = 1..)]
        from: Vec<String>,
        /// Into this directory if it is there, ends with /, or more than one
        /// is moved, the directories it needs made; otherwise, the new path
        /// of the one moved.
        to: String,
    },
    /// Take out files, or directories with all they hold, as one change.
    /// `abo undo` takes it back while it is the last change.
    Rm {
        /// Paths in the books, beginning with corporate/.
        #[arg(required = true, num_args = 1..)]
        paths: Vec<String>,
    },
}

#[derive(Subcommand)]
pub(crate) enum AccountCmd {
    /// The declared accounts. The same as no subcommand.
    List,
    /// Declare an account: its first segment a class, one of Assets,
    /// Liabilities, Equity, Income and Expenses, as Expenses:Rent.
    Add { account: String },
    /// Take out an account nothing uses.
    Remove { account: String },
    /// Rename an account and those under it, as Expenses:Office:Rent to
    /// Expenses:Rent, from a day on: nothing is booked, and a report that
    /// ends before that day has the old name. Within its class.
    Move {
        /// Defaults to today.
        #[arg(long)]
        date: Option<Given<Day>>,
        /// The account, and its new name; more pairs are moved with it, as
        /// one change.
        #[arg(required = true, num_args = 2..)]
        names: Vec<String>,
    },
}

/// A commodity's places, said in words when they are none.
#[derive(Subcommand)]
pub(crate) enum CommodityCmd {
    /// The commodities, with their places. The same as no subcommand.
    List,
    /// Declare a commodity, such as `EUR 2` or `BTC 8`: 0 to 8 places.
    Add {
        code: String,
        /// Its places: the digits after the point, 0 to 8; 2 for most currencies.
        #[arg(allow_negative_numbers = true)]
        places: String,
    },
    /// Take out a commodity nothing is in.
    Remove { code: String },
}

#[derive(Subcommand)]
pub(crate) enum PriceCmd {
    /// The prices. The same as no subcommand.
    List,
    /// What one unit of CODE was worth on DATE: `2026-09-30 BTC 60000.00 EUR`.
    /// An invoice in another commodity is booked at the latest price on or
    /// before its date.
    Add {
        /// The day it was worth that.
        date: String,
        /// The commodity priced, such as USD.
        code: String,
        /// What one unit was worth, and in what: `0.92 EUR`. The commodity
        /// defaults to the company currency.
        #[arg(num_args = 1..=2, required = true, allow_negative_numbers = true)]
        price: Vec<String>,
    },
    /// Take out a price.
    Remove { date: String, code: String },
}

/// What `abo balance` and `abo register` pass on to hledger, beside the query: the
/// list `report::PASSED` holds, which a test keeps in step.
pub(crate) const PASSED_HELP: &str = "Options passed on to hledger: -b --begin -e --end -p --period -D --daily -W --weekly -M --monthly \
-Q --quarterly -Y --yearly --depth -V --market -B --cost -X --exchange --value -O --output-format -E --empty -R --real \
-U --unmarked -P --pending -C --cleared -H --historical -A --average -T --row-total -N --no-total --flat --tree --layout. \
--period (-p) also takes ytd, the year to date. Each account is shown in its own commodity; abo balance shows beside one not in the company's currency what it comes to in it, at the latest price, or at cost where there is none, unless one of -B -V -X --value, a report by period, --tree or -O says how to report it, which hledger then does. abo reads these books alone: any other option is refused. A statement clears postings in abo's own tags, not hledger's \
cleared mark, so --cleared says nothing of reconciling.";

#[derive(Subcommand)]
pub(crate) enum Cmd {
    /// Open the books for a new company in the working directory, or --dir:
    /// one that is there and empty, as git init takes the directory it is
    /// run in. With no flags it asks its questions; with any, or --ni, it
    /// asks nothing, and what is not given is what the question offers.
    Init {
        /// The company's name; its words need no quotes.
        #[arg(required = true)]
        name: Vec<String>,
        #[command(flatten)]
        flags: InitFlags,
    },
    /// Book an entry. POSTINGs are hledger's, each one word: `'Expenses:General
    /// 12.50'`, the commodity after or before the amount unless it is the
    /// company's, `@@ total cost` or `@ unit cost` after one exchanged for
    /// another; one may leave its amount out, to balance the others.
    Post {
        /// Defaults to the document's date, else today.
        #[arg(long)]
        date: Option<Given<Day>>,
        #[arg(long = "desc")]
        description: String,
        /// The filed document it is booked with, by its path or hash: a
        /// receipt, a trade's record.
        #[arg(long)]
        document: Option<Given<String>>,
        /// The partner it is about, by their id, as a salary paid to an
        /// employee: it is then listed on their page.
        #[arg(long)]
        partner: Option<Given<String>>,
        /// The agreement it is about, as a payment for a contract's
        /// services without a bill; --partner defaults to its party, if it
        /// has one.
        #[arg(long)]
        agreement: Option<Given<String>>,
        /// Each the account and its amount, one space or more between them,
        /// in one word: `'Expenses:General 12.50'`, `'Assets:Bank:USD 250.00
        /// USD @@ 230.00 EUR'`, `Assets:Bank` for what balances; or
        /// `Expenses:General=12.50`.
        postings: Vec<String>,
    },
    /// Put a document in the books: a bill's, at
    /// bills/<year>/<date>-<issuer>-<hash>.<ext>, which `abo bill` then books; or, with --for AGREEMENT/N, a contract or an amendment as
    /// signed, at contracts/<agreement>/<date>-<issuer>-<hash>.<ext>.
    File {
        /// The date on it. For an invoice written elsewhere, or its credit
        /// note, its entry's, which it is dated as.
        #[arg(long)]
        date: Option<Given<Day>>,
        /// Who issued it. Not for an invoice written elsewhere, or its credit
        /// note: its PDF is named after the number it prints.
        #[arg(long)]
        issuer: Option<Given<String>>,
        /// The entry it is the document of, by its id, when that is booked
        /// already: a bill, or one booked by `abo post`; or an agreement's
        /// version, as `acme-hosting/2`: its contract or amendment as
        /// signed, kept under contracts/.
        #[arg(long = "for", value_name = "ENTRY|AGREEMENT/N")]
        bill: Option<Given<String>>,
        /// A PDF, JPEG, PNG or WebP.
        src: PathBuf,
    },
    /// Take out a document filed by mistake, by its path or hash: one no
    /// bill names.
    Unfile { document: String },
    /// Say something of a bill or an invoice: written under its entry, and
    /// signed by the commit, with who you are, as git names you, and when.
    Comment {
        /// The bill's id, or the invoice's number, such as 2026-0017; with
        /// --number, left out.
        entry: String,
        /// What to say; a newline in it starts a line.
        text: Option<Given<String>>,
        /// An invoice written elsewhere, by the number it prints: then the
        /// one word after it is what to say.
        #[arg(long)]
        number: Option<Given<String>>,
    },
    /// Take out a comment, by its id, as `abo comments` shows it.
    Uncomment { id: String },
    /// The comments on bills and invoices, with their ids, oldest first; on
    /// one, given its id or number.
    Comments {
        entry: Option<String>,
        /// An invoice written elsewhere, by the number it prints.
        #[arg(long, conflicts_with = "entry")]
        number: Option<String>,
    },
    /// hledger balance, of these books: `abo balance Expenses -M --period 2026`.
    #[command(alias = "bal", after_help = PASSED_HELP)]
    Balance {
        /// An hledger query: account names, desc:WORD, date:2026; and the
        /// options below.
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Book a supplier's bill: its postings, written as `abo post` takes them,
    /// one of which credits what is owed to a liability account, as
    /// `'Expenses:General 400.00' 'Assets:VAT:Input 40.00' Liabilities:Payable`.
    /// Paid when it came, the money account it was paid from in its place,
    /// as `'Expenses:General 12.50' Assets:Bank`: booked as the bill, owed on
    /// the payable (`bill.payable`), and its payment, as one change.
    Bill {
        /// Defaults to the document's date, else today.
        #[arg(long)]
        date: Option<Given<Day>>,
        #[arg(long = "desc")]
        description: String,
        /// The filed document it is the bill of, by its path or hash.
        #[arg(long)]
        document: Option<Given<String>>,
        /// A document to file and book it with, as one change: a scan or a
        /// PDF, dated --date; with --issuer.
        #[arg(long, conflicts_with = "document", requires = "issuer")]
        scan: Option<PathBuf>,
        /// Who issued the --scan, to name the file after.
        #[arg(long, requires = "scan", conflicts_with = "document")]
        issuer: Option<Given<String>>,
        /// Book it though a bill owing the same is booked already within a
        /// week of it: it is another just like it. Not under the same number
        /// of the supplier's, which is that bill whatever is said.
        #[arg(long)]
        again: bool,
        /// The supplier's own number for it, as the bill prints it, if it
        /// has one: one line, without a comma.
        #[arg(long)]
        number: Option<Given<String>>,
        /// The day it is due, if it says: on or after its date. `abo bills`
        /// then says when it is overdue.
        #[arg(long)]
        due: Option<Given<Day>>,
        /// The partner who sent it, by their id. Then two of theirs under
        /// one number are one bill, whatever each owes.
        #[arg(long)]
        partner: Option<Given<String>>,
        /// The day it was paid, when its postings pay it from a money
        /// account and that is not the bill's date: on or after it.
        #[arg(long)]
        paid_on: Option<Given<Day>>,
        /// The total on the bill, in place of postings, with --for: booked
        /// as what it is for, less the VAT in it; that VAT; and the total,
        /// owed on the payable, or paid --paid-from.
        #[arg(long, requires = "what", conflicts_with = "postings")]
        total: Option<Given<Amount>>,
        /// The VAT in --total, reclaimed: in its currency.
        #[arg(long, requires = "total")]
        vat: Option<Given<Amount>>,
        /// With --total: the account the bill is for, as `abo account` lists it.
        #[arg(long = "for", requires = "total")]
        what: Option<Given<String>>,
        /// With --total: the money account that paid it when it came.
        #[arg(long, requires = "total")]
        paid_from: Option<Given<String>>,
        /// As `abo post` takes them.
        postings: Vec<String>,
    },
    /// Issue an invoice: render the PDF and book the receivable.
    Invoice {
        /// The customer's name, then a line of their address each: repeatable,
        /// as `--to 'Nordlicht AG' --to 'Seestrasse 12' --to '8002 Zurich'`.
        /// Defaults to the partner's, with --partner.
        #[arg(long)]
        to: Vec<String>,
        /// The partner it is to, by their id: their name and address are
        /// printed unless --to says others, and their tax number unless
        /// --customer-tax-id does.
        #[arg(long)]
        partner: Option<Given<String>>,
        /// The agreement it is issued under: --partner names one of its
        /// parties, and what is not given is the invoice template's of the
        /// version in force on its date.
        #[arg(long)]
        agreement: Option<Given<String>>,
        /// What it is for, printed on it: a period as hledger reads one,
        /// `2026-01`, or `2026-01-01..2026-01-31`, the end in it.
        #[arg(long)]
        period: Option<Given<Period>>,
        /// Another like invoice NUMBER: its
        /// lines, reference, note, currency, VAT, terms and income account,
        /// to its partner, or to its customer as printed, under its
        /// agreement. What is given here is taken over them; the period is
        /// not kept.
        #[arg(long, value_name = "NUMBER")]
        like: Option<Given<String>>,
        /// `quantity|unit price|description`, repeatable; a negative quantity,
        /// such as a discount's, as it is: `--item -1|20|Discount`.
        #[arg(long = "item", allow_hyphen_values = true)]
        items: Vec<Given<Line>>,
        /// Invoice date. Defaults to today.
        #[arg(long)]
        date: Option<Given<Day>>,
        /// Payment terms. Defaults to invoice.terms_days.
        #[arg(long, allow_hyphen_values = true)]
        due_days: Option<Given<Days>>,
        /// Percent. Defaults to none for a customer known to be in another
        /// country: when both the customer's tax number and the company's
        /// begin with a country's code (as EU VAT numbers do, IE6388047V) and
        /// the two differ. To invoice.vat_rate otherwise: the currency an
        /// invoice is in says nothing of where its customer is. Given, it is
        /// the rate whatever the customer. The invoice says which it took,
        /// and why.
        #[arg(long, allow_hyphen_values = true)]
        vat_rate: Option<Given<Rate>>,
        /// Commodity to invoice in. Defaults to the company currency.
        #[arg(long)]
        currency: Option<Given<String>>,
        /// The customer's own order reference.
        #[arg(long)]
        reference: Option<Given<String>>,
        /// The id of a payment option to print, repeatable. Defaults to all.
        #[arg(long)]
        pay_to: Vec<String>,
        #[arg(long)]
        note: Option<Given<String>>,
        /// The customer's tax registration number, printed under their address.
        #[arg(long, default_value = "")]
        customer_tax_id: String,
        /// The income account it books to, an Income account declared first
        /// (`abo account add`), such as Income:Exports for exports or
        /// reverse-charge sales, to read them apart. Defaults to
        /// invoice.income.
        #[arg(long)]
        income: Option<Given<String>>,
        /// Write the PDF this invoice would have to this file, outside the
        /// books, marked PREVIEW on every page; nothing is booked or numbered.
        #[arg(long, value_name = "FILE.pdf")]
        preview: Option<PathBuf>,
        /// Why no VAT is charged: needed at 0% unless the company is not VAT
        /// registered.
        #[arg(long)]
        vat_reason: Option<Given<String>>,
    },
    /// Profit and loss for a period.
    Pl {
        /// An hledger period expression, e.g. 2026, 2026q1, "last month", or
        /// ytd, the year to date. Without one, all time.
        #[arg(short, long, default_value = "")]
        period: String,
        /// Also write a PDF here.
        #[arg(long)]
        pdf: Option<PathBuf>,
    },
    /// Balance sheet as at a date: `abo bs 2026-12-31`, or `--date`.
    Bs {
        /// Defaults to today.
        #[arg(long)]
        date: Option<String>,
        /// The date, given plainly.
        #[arg(conflicts_with = "date", value_name = "DATE")]
        at: Option<String>,
        /// Also write a PDF here.
        #[arg(long)]
        pdf: Option<PathBuf>,
    },
    /// An account against a statement: what is cleared, what is not yet,
    /// each by the `ENTRY.N` that `abo record` takes.
    Reconcile {
        /// Defaults to the first payment option's account; with none,
        /// Assets:Bank, or where it was moved.
        #[arg(long)]
        account: Option<String>,
        /// The account, given plainly: `abo reconcile Assets:Bank`.
        #[arg(conflicts_with = "account", value_name = "ACCOUNT")]
        at: Option<String>,
        /// Defaults to the one the account is named after, or else the one
        /// it holds, if it holds one; else the company currency.
        #[arg(long)]
        commodity: Option<String>,
        /// Statement date. Defaults to today.
        #[arg(long)]
        date: Option<String>,
        /// The closing balance printed on the statement.
        #[arg(long, allow_hyphen_values = true)]
        balance: Option<String>,
    },
    /// Record a statement (a bank's, a wallet's, a count of the cash box):
    /// its closing balance, and the postings it shows, as `ENTRY.N` from
    /// `abo reconcile`. Once recorded, nothing is booked to the account on or
    /// before its date.
    Record {
        /// Defaults to the first payment option's account; with none,
        /// Assets:Bank, or where it was moved.
        #[arg(long)]
        account: Option<Given<String>>,
        /// Defaults to the one the account is named after, or else the one
        /// it holds, if it holds one; else the company currency.
        #[arg(long)]
        commodity: Option<Given<String>>,
        /// Defaults to today.
        #[arg(long)]
        date: Option<Given<Day>>,
        /// The closing balance printed on the statement, or counted.
        #[arg(long, allow_hyphen_values = true)]
        balance: String,
        /// Every posting to it not yet cleared, dated on or before it.
        #[arg(long)]
        all: bool,
        /// The postings the statement shows, as `ENTRY.N`.
        clears: Vec<String>,
    },
    /// Take out an account's latest statement: of the first payment
    /// option's account, unless --account names another.
    Unrecord {
        /// Defaults to the first payment option's account; with none,
        /// Assets:Bank, or where it was moved.
        #[arg(long)]
        account: Option<Given<String>>,
        /// Defaults to the one the account is named after, or else the one
        /// it holds, if it holds one; else the company currency.
        #[arg(long)]
        commodity: Option<Given<String>>,
    },
    /// Pay a bill or an invoice, in part or in full. DEBT is its id, or an
    /// invoice's number.
    Pay {
        /// A bill's id, as `abo bills` shows it, or an invoice's number, as
        /// `abo invoices` shows it, such as 2026-0003.
        #[arg(required_unless_present = "number")]
        debt: Option<Given<String>>,
        /// An invoice written elsewhere, by the number it prints.
        #[arg(long, conflicts_with = "debt")]
        number: Option<Given<String>>,
        /// Defaults to what it has open. In the debt's commodity, which may
        /// be left out: `400.00`, `1,250.00` or `400.00 USD`.
        #[arg(long, allow_hyphen_values = true)]
        amount: Option<Given<Amount>>,
        /// The money account it is paid from, or, for an invoice, into.
        /// Defaults to the first payment option's that holds what is paid;
        /// else the first whose account in it is declared; else the first
        /// payment option's, its account in what is paid; with none,
        /// Assets:Bank, or where it was moved.
        #[arg(long)]
        from: Option<Given<String>>,
        /// What was paid, when in another commodity than the debt's:
        /// `230.00 EUR`.
        #[arg(long)]
        cost: Option<Given<Amount>>,
        /// Defaults to today.
        #[arg(long)]
        date: Option<Given<Day>>,
    },
    /// Write off what a debt has open, or part of it, to an account for it:
    /// what a customer never pays, to an expense; a credit on an invoice,
    /// to income, which it takes down; what a supplier forgives, or
    /// credits, to income, or against the expense the bill was booked to,
    /// which it takes back.
    WriteOff {
        /// A bill's id, as `abo bills` shows it, or an invoice's number, as
        /// `abo invoices` shows it.
        #[arg(required_unless_present = "number")]
        debt: Option<Given<String>>,
        /// An invoice written elsewhere, by the number it prints.
        #[arg(long, conflicts_with = "debt")]
        number: Option<Given<String>>,
        /// Defaults to what it has open. In the debt's commodity, which may
        /// be left out: `400.00`, `1,250.00` or `400.00 USD`.
        #[arg(long, allow_hyphen_values = true)]
        amount: Option<Given<Amount>>,
        /// A credit, a price reduced, not a debt never paid: the VAT the
        /// debt booked is taken back in proportion, input VAT on a bill,
        /// output VAT on an invoice.
        #[arg(long)]
        credit: bool,
        /// The account it is written off to: an expense account for an
        /// invoice; for a bill, an income account (forgiven, as other income),
        /// or the expense account it was booked to (the cost taken back).
        /// Choose one a VAT box does not count as turnover.
        #[arg(long)]
        to: String,
        /// Defaults to the document's date, else today.
        #[arg(long)]
        date: Option<Given<Day>>,
        /// A credit's credit note, filed, by its path or hash: `abo file`
        /// files it first.
        #[arg(long, requires = "credit")]
        document: Option<Given<String>>,
    },
    /// The latest changes from the log, oldest first, the last change at the
    /// foot, as a terminal shows the end.
    Log {
        /// How many of the latest changes to show.
        #[arg(long, default_value_t = 20)]
        last: usize,
        /// Only the changes made on or after this day, such as today's:
        /// --since 2026-10-07. Then --last is not counted.
        #[arg(long)]
        since: Option<String>,
        /// Only the changes made on or before this day. Then --last is not
        /// counted either.
        #[arg(long)]
        until: Option<String>,
    },
    /// Take back abo's last change, while nothing has happened since; again,
    /// and it is made again.
    Undo {
        /// The change to take back, by its id in abo.log, while it is the
        /// last; the last, unless given.
        change: Option<String>,
    },
    /// Write the files on disk again as the books hold them, and put the
    /// books' branch back where abo left it. What was edited by hand is kept
    /// aside, said where. It makes no commit (MODEL.md §8).
    Restore,
    /// List where invoices ask to be paid; add, change or remove an option.
    PaymentOptions {
        #[command(subcommand)]
        change: Option<PaymentCmd>,
    },
    /// The company's details, as invoices print them. With flags, change
    /// them; a flag left out leaves its detail as it is.
    Company {
        #[arg(long)]
        name: Option<Given<String>>,
        /// A line of the address. Repeatable; `--address ''` clears it.
        #[arg(long)]
        address: Vec<String>,
        #[arg(long)]
        country: Option<Given<String>>,
        #[arg(long)]
        tax_id: Option<Given<String>>,
    },
    /// Whom invoices go to and bills come from: list them, with what they
    /// owe and are owed; add, change or remove one.
    Partner {
        #[command(subcommand)]
        change: Option<PartnerCmd>,
    },
    /// Contracts with partners, in versions, each with its signed copy and,
    /// if wanted, an invoice template. Without a subcommand, the list.
    Agreement {
        #[command(subcommand)]
        change: Option<AgreementCmd>,
    },
    /// Cancel an issued invoice in full with a credit note, numbered next.
    Credit {
        /// Defaults to today.
        #[arg(long)]
        date: Option<Given<Day>>,
        /// Printed at the foot, such as why it is cancelled.
        #[arg(long, default_value = "")]
        note: String,
        /// The invoice's number, as `abo invoices` shows it, such as 2026-0017.
        number: String,
    },
    /// Every invoice and credit note: total, due date, what is open. Newest
    /// first; with --json, in the order of their numbers.
    Invoices {
        /// Only those with something open.
        #[arg(long)]
        open: bool,
    },
    /// Every bill: its id, which `pay`, `write-off` and `revert` take, what it
    /// owes and what is open; then the documents filed and not booked yet,
    /// which `abo bill --document <path> --desc <description> <postings>` books.
    Bills {
        /// Only those with something open.
        #[arg(long)]
        open: bool,
    },
    /// Find entries, with the ids `revert` and `pay` take: those whose
    /// description or an account they post to matches every pattern given,
    /// a regular expression as hledger takes one, case aside: `pens` matches
    /// Expenses too, `^pens$` the description Pens alone. Every entry, given
    /// none.
    Entries {
        patterns: Vec<String>,
    },
    /// Take an entry back: book its exact opposite, and nothing else. While
    /// later entries rest on it, paying it or spending what it brought in,
    /// abo names them, to be reverted first. Its document stays. Of an entry a statement shows, the opposite and what is booked
    /// in its stead are on the account's next statement, where they come to
    /// what the bank moved. An invoice abo issued is cancelled by a credit
    /// note instead.
    Revert {
        /// Defaults to today.
        #[arg(long)]
        date: Option<Given<Day>>,
        /// The entry's id, as `abo entries` shows it.
        entry: String,
        /// Of an invoice written elsewhere: the number its credit note prints.
        #[arg(long)]
        number: Option<Given<String>>,
        /// Of an invoice written elsewhere: its credit note's PDF, filed with it.
        #[arg(long)]
        document: Option<PathBuf>,
    },
    /// Book an invoice the company wrote and sent without abo: its postings,
    /// written as `abo post` takes them, one of which debits what the
    /// customer owes to the receivable, or an account under it, as
    /// `'Assets:Receivable 1081.00' 'Income:Sales -1000.00'
    /// 'Liabilities:VAT:Output -81.00'`; its number as it prints it, and
    /// its PDF as sent.
    BookInvoice {
        /// As the PDF prints it, such as 2026-003.
        #[arg(long)]
        number: String,
        #[arg(long = "desc")]
        description: String,
        /// Defaults to today; the PDF is dated as it.
        #[arg(long)]
        date: Option<Given<Day>>,
        #[arg(long)]
        due: Option<Given<Day>>,
        /// Whom it is to, by their id.
        #[arg(long)]
        partner: Option<Given<String>>,
        /// The agreement it is issued under; --partner defaults to its party.
        #[arg(long)]
        agreement: Option<Given<String>>,
        /// The PDF as it was sent, filed with it.
        #[arg(long)]
        document: Option<PathBuf>,
        postings: Vec<String>,
    },
    /// The configuration, read and changed by keys named as in abo.toml:
    /// company.closed_through closes a period, invoice.terms_days sets the
    /// payment terms. One key is
    /// read with `abo config get company.name`.
    Config {
        #[command(subcommand)]
        change: Option<ConfigCmd>,
    },
    /// The corporate documents: the articles, registry extracts, minutes,
    /// in directories under corporate/ arranged as you like.
    Corporate {
        #[command(subcommand)]
        change: Option<CorporateCmd>,
    },
    /// The declared accounts.
    Account {
        #[command(subcommand)]
        change: Option<AccountCmd>,
    },
    /// The declared commodities.
    Commodity {
        #[command(subcommand)]
        change: Option<CommodityCmd>,
    },
    /// The declared prices.
    Price {
        #[command(subcommand)]
        change: Option<PriceCmd>,
    },
    /// What is wrong with the books, by file and line, and how each is
    /// mended. A file of abo's edited by hand is noted, and is no problem of
    /// the books: they are read from abo's commits.
    Check,
    /// hledger register, of these books: `abo register Expenses:Hosting --period 2026`.
    /// `abo entries` finds an entry's id.
    #[command(alias = "reg", after_help = PASSED_HELP)]
    Register {
        /// An hledger query: account names, desc:WORD, date:2026; and the
        /// options below.
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
}


/// `--payment`'s value, a TOML inline table of a payment option's answers,
/// such as `{ kind = "bank", iban = "CH93 0076 2011 6238 5295 7" }`, as the
/// answers under `prefix`. What it leaves out is what the question offers.
fn payment_flag(s: &str, prefix: &str) -> Result<questions::Answers> {
    use anyhow::Context as _;
    let t: toml::Table = toml::from_str(&format!("p = {s}")).with_context(|| format!("--payment {s}: not a TOML inline table"))?;
    let t = t.get("p").and_then(toml::Value::as_table).with_context(|| format!("--payment {s}: not a TOML inline table"))?;
    let fields = ["kind", "id", "label", "holder", "iban", "bic", "bank", "network", "wallet", "address", "details", "account"];
    t.iter()
        .map(|(k, v)| {
            if !fields.contains(&k.as_str()) {
                anyhow::bail!("--payment {s}: {k:?} is not one of {}", fields.join(", "));
            }
            // Lines, for bank and details: one, or a list.
            let v = match v {
                toml::Value::Array(lines) if matches!(k.as_str(), "bank" | "details") => {
                    lines.iter().map(|l| l.as_str().map(String::from)).collect::<Option<Vec<_>>>().with_context(|| format!("--payment {s}: {k} is not a list of lines"))?.join("\n")
                }
                v => v.as_str().with_context(|| format!("--payment {s}: {k} is not a string"))?.to_string(),
            };
            // The wallet's address, as payment-options takes it, or as abo.toml names it.
            let k = if k == "wallet" { "address" } else { k.as_str() };
            Ok((format!("{prefix}{k}"), v))
        })
        .collect()
}
