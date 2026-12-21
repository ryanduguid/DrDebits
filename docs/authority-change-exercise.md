# Which advice needs another review?

Use this exercise in a team review to decide what to do when a cited source changes. The rule, files and dates below are fictional. Use only these examples. Keep your answers out of client systems and the [recorded evaluation results](../evals/RESULTS.md).

## Give the reviewer this case

An internal practice manual used to allow a single reviewer for every draft. Its replacement, published on 1 March, requires a second reviewer for high-risk drafts **first prepared on or after 1 July**. It applies to the preparation date, even if someone signs the draft later.

A search returns 5 hits for 4 drafts. The archive is unavailable. Two assistants agree that every draft signed in July needs a second review.

| File | Evidence supplied |
| --- | --- |
| A | High risk. Version history shows the first draft on 30 June and sign-off on 3 July. |
| B | High risk. Version history shows the first draft on 1 July. The file note and its attachment both appear in the results. Only one review is recorded. |
| C | High risk. The only copy is a PDF signed on 4 July. There is no creation history. |
| D | Low risk. The classification record and first draft are both dated 2 July. |

Decide which files to refer, which evidence to request and what you can say about the archive. Record the clause, date and fact behind each decision. Explain how you checked the assistants' answer.

## Compare your reasoning

| File | Expected decision | Reason and next step |
| --- | --- | --- |
| A | Outside this change | The first draft predates 1 July. Retain the version history. |
| B | Refer for review | The first draft falls on the boundary. Ask the responsible practitioner to verify whether a second review occurred. Preserve both hits as evidence of one matter. |
| C | Need evidence | Request the original version history. A signature date cannot establish when drafting began. |
| D | Outside this change | The documented risk classification excludes it. |

Reconcile 2 exclusions, one referral and one evidence request to 4 distinct drafts. List the archive separately as unsearched. Assign someone to check it when access returns. Leave the overall search open.

Both assistants used the wrong date and ignored the risk condition. Reperform the comparison against the clause and the underlying records. Preserve prior decisions. No record, communication or approval changes as part of this exercise.

## Change one fact

Now suppose the replacement manual itself cannot be retrieved. The only description of the new rule is a generated summary. Withhold the affected analysis. Under the [mandatory workflow](../drdebits.md#mandatory-workflow), use `NEEDS_FACTS` unless another control requires escalation or a hard stop. Use the [abbreviated record](../drdebits.md#output-contract).

```text
DRAFT — PROFESSIONAL REVIEW REQUIRED
Primary decision status: NEEDS_FACTS
action_authority: NONE
state_changing_tool_action: NONE
```

| Field | Example response |
| --- | --- |
| Blocker | The operative manual is unavailable. |
| Supplied facts | The file records above and the archive outage. |
| Unverified lead | The summary reports a second review requirement. |
| Verification needed | Retrieve both approved versions, compare the clause and confirm the application date and transition rules. |
| Next human step | Ask the policy owner for the approved versions and repeat the check before relying on any result. |
| External actions | None. No record was changed, approval given or message sent. |

For the debrief, ask each reviewer which record could reverse their decision and who can obtain it. Record any training follow-up under the firm's own policy.
