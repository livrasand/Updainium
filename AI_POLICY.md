# Generative AI Usage Policy in Updainium

Updainium allows the responsible, human-supervised use of generative AI tools. AI can assist with coding, code review, documentation, translation, and repetitive work, but people remain fully responsible for every contribution and communication.

## Allowed uses

Generative AI tools may be used to assist with:

- Generating, refactoring, or explaining source code.
- Reviewing code, tests, and documentation.
- Writing or improving tests.
- Drafting documentation, release notes, translations, and summaries.
- Automating repetitive or monotonous development tasks.
- Other project-related work that a human reviews and takes responsibility for.

AI-assisted contributions are welcome only when a human contributor:

- Supervises the work and understands the result.
- Reviews every change before submitting it.
- Tests the change and verifies that it behaves as intended.
- Checks for security, privacy, licensing, and supply-chain risks.
- Can explain and maintain the submitted code.

## Cybersecurity requirements

Security must receive extra attention in AI-assisted work. Contributors must review AI-generated or AI-modified code for issues such as:

- Injection vulnerabilities (SQL, command, template, log, and similar).
- Path traversal and unsafe file handling.
- Unsafe deserialization or parsing of untrusted input.
- Arbitrary code or command execution.
- Credential, token, or secret leakage.
- Improper access control and authorization checks.
- Dependency confusion, malicious packages, and supply-chain risks.
- Exposure of private user data or non-public vulnerability details.
- Insecure defaults, weak cryptography, and missing input validation.

Do not paste secrets, credentials, private user data, or non-public security details into AI tools unless the tool and the specific use are approved for that data. AI-generated security-sensitive changes must be reviewed with the same or greater care as any other contribution.

## Prohibited uses

The following are not allowed:

- Fully autonomous AI agents or automated accounts opening issues, pull requests, comments, discussions, reviews, or any other project content.
- Submitting AI-generated content without human review and responsibility.
- Using AI to impersonate a person, misrepresent authorship, spam, or mass-produce low-quality contributions.
- Using AI to generate malware, exploit code, or content intended to bypass security controls.
- Publishing private data, credentials, or non-public vulnerability information through AI tools.
- Using AI to harass, abuse, or target contributors or users.

## Disclosure

When AI assistance is substantial, disclose it in the issue, pull request, or commit description, for example: "AI-assisted, human-reviewed." Disclosure helps maintainers review the change with the appropriate level of scrutiny.

## Enforcement

Contributions that violate this policy may be closed or rejected, and participating accounts may be blocked. Maintainers may ask contributors to clarify how AI was used and to provide evidence of human review.