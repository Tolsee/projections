```text
Enforces each projection's structural rules on one revision. A projection's rules live beside its definition,
in .github/projections/<id>/rules.yaml, and are read from the same revision as the extraction they judge:
  extract   the revision is extracted, as projections show does
  evaluate  every rule judges that one extraction: pass, violation, inconclusive or error
  match     violations are matched with the rules' exceptions; an entry that matches no violation is stale,
            and a budget above the violations it covers is loose
```

Each rule's enforcement is what its outcome means for the step: `fail` for a
required rule with an unexcepted violation, a rule that errs, or a stale or
loose exception; `warn` for an advisory rule's violation or an inconclusive
rule; `pass` otherwise.

Exit status: 0 when every projection passes or only warns, 1 when any fails
(with --strict, an inconclusive rule fails too), 2 for an invalid command line,
such as a --from file that is neither a saved extraction nor extractor output.
--json prints the projections.enforce document, one projections.verification
document per projection, or for an input error a projections.error document
(INVALID_INPUT, or INVALID_EXTRACTION for extractor output the Engine rejects).

--from FILE judges a saved extraction instead of extracting: a
projections.extraction document, as projections show --output writes it, whose
digest and projection it checks and which it judges as the revision it records,
by that revision's rules; or extractor output, which the working tree's
definition makes a document.

Each violation is located in the code: the first file of the revision its items'
evidence cites, with the line when the extraction records one, else its rule in
the rules file. --sarif FILE also writes the result as SARIF 2.1.0 for GitHub
code scanning: a result per unexcepted violation, stale or loose exception,
erring or inconclusive rule, and projection whose rules couldn't be enforced,
each fingerprinted by its rule and the violation's keys, not its line, so an
alert stays the same alert while its file changes (at most 25,000 results).

--record rewrites the working tree's rules files from this evaluation, keeping
their comments and order: it removes stale exceptions, moves an entry whose IDs
the extraction declares renamed (the definition's correspondence) with its
reason, lowers loose budgets and records the extractor's identity version. --add
also appends an exact exception for each violation no entry matches, with an
empty reason to write.
