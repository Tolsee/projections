import test from 'node:test'
import assert from 'node:assert/strict'
import {spawn, spawnSync} from 'node:child_process'
import {
  chmodSync,
  copyFileSync,
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  realpathSync,
  symlinkSync,
  truncateSync,
  writeFileSync,
} from 'node:fs'
import {tmpdir} from 'node:os'
import path from 'node:path'
import {fileURLToPath} from 'node:url'
import {Ajv2020} from 'ajv/dist/2020.js'
import {cliArguments} from '../src/cli-arguments.mjs'
import {fakeGitHub} from './fake-github.mjs'
import {
  artifactManifest,
  artifactPath,
  artifactProblems,
  commentBody,
  commentMarker,
  drawThemes,
  eventSubject,
  expectedDigest,
  extractionPresence,
  gitBlobSha,
  githubOutput,
  newestInMajor,
  readProfile,
  releaseAsset,
  releaseTag,
  sha256,
  snapshotIds,
  snapshotIndex,
  snapshotName,
  snapshotNotes,
  snapshotPlan,
  splitBatch,
  uploadsSarif,
  summaryMarkdown,
  writerProfile,
} from '../src/lib.mjs'
import {deprecationWarnings} from '../src/deprecated.mjs'
import {maxWidthInput} from '../src/max-width.mjs'
import {
  deprecatedPublishNames,
  deprecatedPublishOptions,
  maxImageBytes,
  publishTarget,
  repositoryDirectory,
  subjectProblem,
} from '../src/publish-target.mjs'
import {releaseSignerPattern} from '../src/release.mjs'
import {executableOnPath} from '../src/tools.mjs'

const root = fileURLToPath(new URL('../../../../', import.meta.url))
const cli = path.join(root, `packages/cli/dist/projections${process.platform === 'win32' ? '.exe' : ''}`)
// The built CLI's version: the release version every shipped manifest carries when built from the release's commit,
// else the `<next>-dev.<commit>` a development build reports.
const cliVersion = existsSync(cli)
  ? spawnSync(cli, ['--version'], {encoding: 'utf8'})
      .stdout.trim()
      .replace(/^projections /u, '')
  : JSON.parse(readFileSync(path.join(root, 'packages/cli/package.json'), 'utf8')).version
// The manifest the Action writes is version 1's, which refers to version 0's shared definitions.
const artifactSchemas = new Ajv2020({strict: true, strictTuples: false})
for (const version of [0, 1]) {
  artifactSchemas.addSchema(JSON.parse(readFileSync(path.join(root, `packages/schemas/schemas/artifact/v${version}.json`), 'utf8')))
}
const validateManifest = artifactSchemas.getSchema('https://schemas.projections.githubnext.com/artifact/v1.json')
const validateVerification = new Ajv2020({strict: true, strictTuples: false}).compile(
  JSON.parse(readFileSync(path.join(root, 'packages/schemas/schemas/verification/v0.json'), 'utf8')),
)
// Verification documents the rules evaluator made (packages/comparators/rules/tests/verifications.rs).
const madeVerifications = JSON.parse(readFileSync(path.join(root, 'packages/schemas/fixtures/verifications.json'), 'utf8')).cases
const repeatedSha = character => character.repeat(40)

test('release assets follow GitHub CLI precompiled extension names; tags come from input or the action ref', () => {
  assert.equal(releaseAsset('Linux', 'X64'), 'gh-projections-linux-amd64')
  assert.equal(releaseAsset('macOS', 'ARM64'), 'gh-projections-darwin-arm64')
  assert.equal(releaseAsset('Windows', 'X64'), 'gh-projections-windows-amd64.exe')
  assert.throws(() => releaseAsset('Linux', 'ARM'), /build-from-source/u)
  assert.equal(releaseTag('', 'v0.2.1'), 'v0.2.1')
  assert.equal(releaseTag('', 'main'), undefined)
  assert.equal(releaseTag('latest', 'v0.2.1'), undefined)
  assert.equal(releaseTag('0.3.0', 'v0.2.1'), 'v0.3.0')
  assert.throws(() => releaseTag('v1; rm -rf /', ''), /version must be/u)
  // uses: …@v0 and @v0.1.0; @latest, a branch or a commit SHA install the latest release.
  assert.equal(releaseTag('', 'v0'), 'v0')
  assert.equal(releaseTag('', 'v0.1.0'), 'v0.1.0')
  assert.equal(releaseTag('', 'latest'), undefined)
  assert.equal(releaseTag('', ''), undefined)
  assert.equal(releaseTag(undefined, undefined), undefined)
  assert.equal(releaseTag('', repeatedSha('a')), undefined)
  assert.equal(releaseTag('v0', 'v1.0.0'), 'v0')
  assert.equal(releaseTag('1', ''), 'v1')
  const sums = `${'a'.repeat(64)}  gh-projections-linux-amd64\n${'b'.repeat(64)} *gh-projections-darwin-arm64\n`
  assert.equal(expectedDigest(sums, 'gh-projections-darwin-arm64'), 'b'.repeat(64))
  assert.throws(() => expectedDigest(sums, 'gh-projections-windows-amd64.exe'), /exactly once/u)
  assert.throws(() => expectedDigest(sums + sums, 'gh-projections-linux-amd64'), /exactly once/u)
  // A release's <asset>.sha256 as release-checksums.mjs writes it, one sha256sum line, and as dist 0.34.0 wrote it,
  // marked binary with a blank line after it.
  assert.equal(expectedDigest(`${'c'.repeat(64)}  gh-projections-linux-arm64\n`, 'gh-projections-linux-arm64'), 'c'.repeat(64))
  assert.equal(expectedDigest(`${'c'.repeat(64)} *gh-projections-linux-arm64\n\n`, 'gh-projections-linux-arm64'), 'c'.repeat(64))
})

test('a major tag installs its newest stable release, never a prerelease, draft or later major', () => {
  const releases = [
    {tagName: 'v1.0.0', isDraft: false, isPrerelease: false},
    {tagName: 'v0.10.0-beta.1', isDraft: false, isPrerelease: true},
    {tagName: 'v0.9.0', isDraft: true, isPrerelease: false},
    {tagName: 'v0.2.0', isDraft: false, isPrerelease: false},
    {tagName: 'v0.10.1', isDraft: false, isPrerelease: false},
    {tagName: 'v0.10.0', isDraft: false, isPrerelease: false},
    {tagName: 'v0', isDraft: false, isPrerelease: false},
  ]
  assert.equal(newestInMajor(releases, 'v0'), 'v0.10.1')
  assert.equal(newestInMajor(releases, 'v1'), 'v1.0.0')
  assert.throws(() => newestInMajor(releases, 'v2'), /No stable v2\.x\.y release/u)
  assert.throws(() => newestInMajor([{tagName: 'v3.0.0-rc.1', isDraft: false, isPrerelease: true}], 'v3'), /No stable/u)
})

test('a step output with a line break is delimited, so its lines set no other output', () => {
  assert.equal(githubOutput('cli-path', '/tmp/projections', 'EOF_1'), 'cli-path=/tmp/projections\n')
  assert.equal(
    githubOutput('cli-version', 'projections 0.4.0\ncli-path=/evil', 'EOF_1'),
    'cli-version<<EOF_1\nprojections 0.4.0\ncli-path=/evil\nEOF_1\n',
  )
  assert.throws(() => githubOutput('cli-version', 'a\nEOF_1', 'EOF_1'), /its own delimiter/u)
})

test('the install picks one release, verifies it to the approved job and tag, and asks no API', async () => {
  const {
    attestationIdentityProblem,
    latestFloor,
    latestTagFromRedirect,
    majorFromCheckout,
    predatesBundles,
    projectionsRepositoryId,
    releaseDownloadUrl,
    releaseSignerIdentity,
  } = await import('../src/release.mjs')
  // githubnext/projections's repository ID is pinned, not looked up; the release workflow checks it against the
  // repository's own ID (GITHUB_REPOSITORY_ID) whenever it attaches a bundle.
  const approval = readFileSync(path.join(root, '.github/workflows/release-approval.yml'), 'utf8')
  assert.ok(approval.includes(`[ "$repository_id" != ${projectionsRepositoryId} ]`))
  // The release workflow requires a bundle beside every executable the Action can install, and no other route exists.
  const installable = ['Linux', 'macOS', 'Windows'].flatMap(os => ['X64', 'ARM64'].map(arch => releaseAsset(os, arch)))
  const listed = approval.slice(approval.indexOf('for name in ') + 'for name in '.length)
  const required = listed
    .slice(0, listed.indexOf('; do'))
    .split(/[\s\\]+/u)
    .filter(Boolean)
  assert.deepEqual(required.toSorted(), installable.toSorted())
  assert.equal(
    releaseDownloadUrl('githubnext/projections', 'v0.4.0', 'gh-projections-linux-amd64'),
    'https://github.com/githubnext/projections/releases/download/v0.4.0/gh-projections-linux-amd64',
  )
  // releases/latest redirects to the latest release's page, whose tag is pinned; anything else is refused.
  const latest = (status, location) => latestTagFromRedirect('githubnext/projections', status, location)
  assert.equal(latest(302, 'https://github.com/githubnext/projections/releases/tag/v0.4.0'), 'v0.4.0')
  assert.equal(latest(302, 'https://github.com/GitHubNext/Projections/releases/tag/v0.5.0-rc.1'), 'v0.5.0-rc.1')
  assert.throws(() => latest(200, ''), /answered HTTP 200 without redirecting/u)
  assert.throws(
    () => latest(302, 'https://github.com/octo-org/other/releases/tag/v0.4.0'),
    /not to one of githubnext\/projections's releases/u,
  )
  assert.throws(() => latest(302, 'https://evil.example/githubnext/projections/releases/tag/v0.4.0'), /not to one of/u)
  assert.throws(() => latest(302, 'http://github.com/githubnext/projections/releases/tag/v0.4.0'), /not to one of/u)
  assert.throws(() => latest(302, 'https://github.com/githubnext/projections/releases/tag/main'), /not to one of/u)
  // Every verified attestation's certificate must name exactly the approved job at this tag, in the expected repository
  // ID, which a renamed or impostor repository lacks. gh up to 2.101.0 matched --signer-workflow as a prefix, so a
  // workflow whose path only begins with release-approval.yml must fail here too.
  const identity = {
    repository: 'githubnext/projections',
    tag: 'v0.5.0',
    repositoryId: '1457238537',
  }
  const signer = 'https://github.com/githubnext/projections/.github/workflows/release-approval.yml@refs/tags/v0.5.0'
  const signed = (certificate = {}) => ({
    verificationResult: {
      signature: {
        certificate: {
          issuer: 'https://token.actions.githubusercontent.com',
          subjectAlternativeName: signer,
          sourceRepositoryRef: 'refs/tags/v0.5.0',
          sourceRepositoryIdentifier: '1457238537',
          ...certificate,
        },
      },
    },
  })
  assert.equal(releaseSignerIdentity('githubnext/projections', 'v0.5.0'), signer)
  // gh matches the same identity, anchored, with the owner and name in any case and the rest exact.
  const pattern = new RegExp(releaseSignerPattern('GitHubNext/Projections', 'v0.5.0'), 'u')
  assert.ok(pattern.test(signer))
  for (const other of [
    `${signer}-rc.1`,
    signer.replace('v0.5.0', 'v0x5.0'),
    signer.replace('@', '-impostor.yml@'),
    signer.replace('release-approval', 'Release-Approval'),
  ]) {
    assert.ok(!pattern.test(other), other)
  }
  assert.equal(attestationIdentityProblem([signed(), signed()], identity), undefined)
  // GitHub compares the owner and name without case; the rest of the identity is exact.
  assert.equal(
    attestationIdentityProblem(
      [
        signed({
          subjectAlternativeName: signer.replace('githubnext/projections', 'GitHubNext/Projections'),
        }),
      ],
      identity,
    ),
    undefined,
  )
  assert.match(
    attestationIdentityProblem([signed(), signed({sourceRepositoryIdentifier: '42'})], identity),
    /repository ID 42, not 1457238537/u,
  )
  assert.match(attestationIdentityProblem([{}], identity), /repository ID \(none\)/u)
  for (const subjectAlternativeName of [
    signer.replace('@', '-impostor.yml@'),
    signer.replace('release-approval.yml', 'release.yml'),
    signer.replace('release-approval.yml', 'Release-Approval.yml'),
    `${signer}-rc.1`,
    signer.replace('v0.5.0', 'v0.4.0'),
    signer.replace('https://github.com/', 'https://octo-corp.ghe.com/'),
    undefined,
  ]) {
    assert.match(
      attestationIdentityProblem([signed({subjectAlternativeName})], identity),
      /an attestation was signed by .*, not https:\/\/github\.com\/githubnext/u,
    )
  }
  assert.match(
    attestationIdentityProblem([signed({sourceRepositoryRef: 'refs/tags/v0.4.0'})], identity),
    /made for refs\/tags\/v0\.4\.0, not refs\/tags\/v0\.5\.0/u,
  )
  assert.match(attestationIdentityProblem([signed({issuer: 'https://evil.example'})], identity), /issued by https:\/\/evil\.example/u)
  assert.match(attestationIdentityProblem([], identity), /no verified attestation/u)
  assert.match(attestationIdentityProblem(null, identity), /no verified attestation/u)
  // `latest` is never older than the Action's own release: its version, or a -dev version's base. A prerelease Action
  // sets no floor, since the latest stable release is older than it.
  assert.equal(latestFloor('0.7.0'), 'v0.7.0')
  assert.equal(latestFloor('0.7.0-dev.abc1234'), 'v0.7.0')
  assert.equal(latestFloor('0.7.0-rc.1'), undefined)
  for (const version of [undefined, '', 'main', 'v0.7.0']) assert.equal(latestFloor(version), undefined, String(version))
  // Releases up to v0.6.0, and that release's prereleases, have no attached bundle, so the Action can't install them.
  for (const tag of ['v0.1.0', 'v0.5.0', 'v0.6.0-rc.1', 'v0.6.0']) assert.equal(predatesBundles(tag), true, tag)
  for (const tag of ['v0.6.1-rc.1', 'v0.6.1', 'v0.7.0', 'v0.10.0', 'v1.0.0', 'main', 'v0', undefined]) {
    assert.equal(predatesBundles(tag), false, String(tag))
  }
  // @v0 reads the release from the Action's own checkout; anything else can't tell, and says why.
  const own = (ref, version, from = 'githubnext/projections') => ({ref, version, repository: from})
  assert.deepEqual(majorFromCheckout('v0', own('v0', '0.4.0')), {tag: 'v0.4.0'})
  assert.deepEqual(majorFromCheckout('v0', own('v0', '0.4.0', 'GitHubNext/Projections')), {tag: 'v0.4.0'})
  assert.match(
    majorFromCheckout('v0', own('v0', '0.4.0', 'octo-org/projections-fork')).reason,
    /comes from octo-org\/projections-fork, not githubnext\/projections/u,
  )
  assert.match(majorFromCheckout('v0', own('v0', '0.4.0', '')).reason, /an unknown repository/u)
  assert.match(majorFromCheckout('v0', own('main', '0.4.0')).reason, /runs from main, not v0/u)
  assert.match(majorFromCheckout('v0', own('v0.3.0', '0.3.0')).reason, /runs from v0\.3\.0/u)
  assert.match(majorFromCheckout('v0', own('', '0.4.0')).reason, /an unknown ref/u)
  assert.match(majorFromCheckout('v0', own('v0', undefined)).reason, /\(unreadable\) is not a stable v0\.x\.y/u)
  assert.match(majorFromCheckout('v0', own('v0', '0.5.0-beta.1')).reason, /not a stable v0\.x\.y/u)
  assert.match(majorFromCheckout('v1', own('v1', '0.4.0')).reason, /not a stable v1\.x\.y/u)
  assert.match(majorFromCheckout('v1', own('v1', '10.0.0')).reason, /not a stable v1\.x\.y/u)
})

test('events: a pull request projects the checked-out merge commit, a push its commit; others are refused', () => {
  const event = {pull_request: {number: 7, base: {sha: repeatedSha('a')}, head: {sha: repeatedSha('b')}}}
  // The commit the job checked out (GITHUB_SHA, GitHub's merge commit), and nothing else.
  const projected = eventSubject('pull_request', event, 'refs/pull/7/merge', {sha: repeatedSha('e')})
  assert.deepEqual(projected, {kind: 'pull-request', number: 7, base: repeatedSha('a'), head: repeatedSha('b'), revision: repeatedSha('e')})
  assert.deepEqual(cliArguments(projected, {trust: false, output: 'o'}), [
    'show',
    '--all',
    repeatedSha('e'),
    '--json',
    '--output',
    'o',
    '--in-place',
  ])
  assert.throws(() => eventSubject('pull_request', event, 'refs/pull/7/merge'), /GITHUB_SHA/u)
  assert.deepEqual(cliArguments({kind: 'push', ref: 'refs/heads/main', revision: repeatedSha('d')}, {trust: true, output: 'o'}), [
    'show',
    '--all',
    repeatedSha('d'),
    '--json',
    '--output',
    'o',
    '--trust',
    '--in-place',
  ])
  assert.deepEqual(cliArguments(projected, {trust: false, output: 'o', sarif: 's'}).slice(-3), ['--in-place', '--sarif', 's'])
  assert.deepEqual(eventSubject('push', {after: repeatedSha('d')}, 'refs/heads/main'), {
    kind: 'push',
    ref: 'refs/heads/main',
    revision: repeatedSha('d'),
  })
  assert.throws(() => eventSubject('push', {after: '0'.repeat(40)}, 'refs/heads/main'), /deleted/u)
  assert.throws(() => eventSubject('pull_request_target', {}), /secrets/u)
  assert.throws(
    () => eventSubject('pull_request', {pull_request: {number: 7, base: {sha: 'main'}, head: {sha: repeatedSha('b')}}}),
    /base or head/u,
  )
})

test('a batch splits into one verified document per projection, error items keep bounded diagnostics, and the comment summarizes them', () => {
  const subject = {kind: 'pull-request', number: 7, base: repeatedSha('a'), head: repeatedSha('b'), revision: repeatedSha('e')}
  const extraction = {format: 'projections.extraction', version: 0, projection: {id: 'services', title: 'Services'}}
  const batch = {
    format: 'projections.batch',
    version: 0,
    operation: 'show',
    failed: 2,
    results: [
      {id: 'services', status: 'extracted', extraction, notices: []},
      {
        id: 'flags',
        status: 'error',
        definition: {title: 'Feature flags'},
        diagnostics: [{severity: 'error', code: 'TRUST_REQUIRED', path: '', message: 'x'.repeat(5000)}],
      },
      // Its build outputs aren't on disk: nothing in this job produced them.
      {
        id: 'api-usage',
        status: 'error',
        diagnostics: [
          {
            severity: 'error',
            code: 'BUILD_OUTPUTS_UNAVAILABLE',
            path: '',
            message: 'Build outputs unavailable at eeeeeee: no file matches target/rewrite/**/*.csv',
          },
        ],
      },
    ],
  }
  const options = {
    subject,
    repository: {id: 1, owner: 'octo-org', name: 'delivery'},
    run: {id: 10, attempt: 2},
    cli: 'projections 0.0.0',
    action: 'githubnext/projections@v0',
    trust: false,
  }
  const {manifest, files} = splitBatch(batch, options)
  assert.equal(validateManifest(manifest), true, JSON.stringify(validateManifest.errors))
  assert.deepEqual(manifest.subject, subject)
  assert.deepEqual([...files.keys()].toSorted(), [artifactManifest, 'projections/services.json'])
  assert.equal(manifest.projections[0].sha256, sha256(files.get('projections/services.json')))
  assert.equal(manifest.projections[1].status, 'error')
  assert.equal(manifest.projections[1].title, 'Feature flags')
  assert.equal(manifest.projections[1].diagnostics[0].message.length, 4096)
  assert.equal(manifest.projections[2].status, 'not-produced')
  assert.equal(manifest.projections[0].notices, undefined)
  // A comparison is never what the Action produces.
  assert.throws(() => splitBatch({...batch, operation: 'compare'}, options), /show batch/u)
  assert.throws(() => splitBatch({...batch, results: [{id: '../x', status: 'extracted', extraction}]}, options), /Invalid/u)
  assert.throws(
    () => splitBatch({...batch, results: [{id: 'a', status: 'changed', comparison: {format: 'projections.comparison'}}]}, options),
    /Unknown status changed/u,
  )
  assert.throws(() => splitBatch({...batch, results: [{id: 'a', status: 'extracted'}]}, options), /no extraction document/u)
  assert.throws(
    () => splitBatch({...batch, results: Array.from({length: 61}, (_, index) => ({id: `p${index}`, status: 'error'}))}, options),
    /At most 60/u,
  )
  // An old manifest's comparison subject and statuses aren't this version's.
  assert.equal(
    validateManifest({...manifest, subject: {...subject, revision: undefined, mergeBase: repeatedSha('c'), definition: 'base'}}),
    false,
  )
  const documents = new Map(
    [...files].filter(([file]) => file !== artifactManifest).map(([file, bytes]) => [file.slice(12, -5), JSON.parse(bytes)]),
  )
  const body = commentBody(manifest, documents)
  assert.ok(body.startsWith(commentMarker))
  assert.match(body, /Projected \x60eeeeeee\x60 \(the merge commit of pull request #7\): 1 extracted, 1 failed, 1 not produced\./u)
  assert.match(body, /\| \x60api-usage\x60 \| Not produced \|/u)
  assert.match(body, /<strong>Feature flags<\/strong> \(<code>flags<\/code>\): failed/u)
  assert.match(body, /<strong>api-usage<\/strong> \(<code>api-usage<\/code>\): not produced<\/summary>/u)
  assert.match(body, /- \x60BUILD_OUTPUTS_UNAVAILABLE\x60: Build outputs unavailable/u)
  assert.match(body, /- \x60TRUST_REQUIRED\x60: x{100}/u)
  // How to compare it: CI's extractions of the merge commit and of the base branch commit it merged.
  assert.match(
    body,
    new RegExp(`\x60git fetch origin ${repeatedSha('e')}\x60 and \x60projections compare --ci --all e{12}\\^1\\.\\.e{12}\x60`, 'u'),
  )
  // A hosted view is linked only when one is configured.
  assert.doesNotMatch(body, /https?:\/\//u)
  assert.match(
    commentBody(manifest, documents, {hostedUrl: 'https://projections.example/'}),
    /\[View them on projections\.example\]\(https:\/\/projections\.example\/octo-org\/delivery\/pull\/7\)/u,
  )
  // eslint-disable-next-line no-script-url -- The script URL is the input the test refuses.
  assert.throws(() => commentBody(manifest, documents, {hostedUrl: 'javascript:alert(1)'}), /http\(s\) origin/u)

  // A push says which ref, and compares with the commit's parent.
  const push = {kind: 'push', ref: 'refs/heads/main', revision: repeatedSha('d')}
  const shown = splitBatch({...batch, results: [batch.results[0]]}, {...options, subject: push})
  assert.equal(validateManifest(shown.manifest), true, JSON.stringify(validateManifest.errors))
  const summary = summaryMarkdown(shown.manifest, new Map())
  assert.match(summary, /Projected \x60ddddddd\x60 \(\x60refs\/heads\/main\x60\): 1 extracted\./u)
  assert.match(summary, /\x60projections compare --ci --all d{12}\^\.\.d{12}\x60/u)
})

/** A show batch of `ids`, each extracted with a verification (its rules' findings), as the CLI writes one. */
function verifiedBatch(ids) {
  const verification = id => ({format: 'projections.verification', version: 0, projection: id, enforcement: 'pass', results: []})
  return {
    format: 'projections.batch',
    version: 0,
    operation: 'show',
    failed: 0,
    results: ids.map(id => ({id, status: 'extracted', extraction: {format: 'projections.extraction', id}, verification: verification(id)})),
  }
}
const splitOptions = {
  subject: {kind: 'push', ref: 'refs/heads/main', revision: repeatedSha('c')},
  repository: {id: 1, owner: 'o', name: 'r'},
  run: {id: 1, attempt: 1},
  cli: 'projections 0.0.0',
  trust: false,
}

test("every document has its role's own path, whatever the IDs, in either order, within the manifest grammar", () => {
  const long = ['x'.repeat(87), 'y'.repeat(88), 'z'.repeat(100)]
  for (const ids of [
    ['api', 'api.verification', ...long],
    ['api.verification', 'api', ...long.toReversed()],
  ]) {
    const {manifest, files} = splitBatch(verifiedBatch(ids), splitOptions)
    assert.equal(validateManifest(manifest), true, JSON.stringify(validateManifest.errors))
    assert.equal(manifest.version, 1)
    // A manifest and two documents per projection, none replacing another.
    assert.equal(files.size, 1 + ids.length * 2)
    for (const entry of manifest.projections) {
      assert.equal(entry.path, artifactPath(entry.id, 'extraction'))
      assert.equal(entry.verification.path, artifactPath(entry.id, 'verification'))
      assert.equal(JSON.parse(files.get(entry.path)).id, entry.id)
      assert.equal(JSON.parse(files.get(entry.verification.path)).projection, entry.id)
      assert.equal(sha256(files.get(entry.verification.path)), entry.verification.sha256)
    }
  }
  // Paths that differ only in case are one file where the artifact is downloaded to a case-insensitive volume (macOS,
  // Windows), so they are refused in either order; distinct names in mixed case are not.
  for (const ids of [
    ['api', 'API'],
    ['API', 'api'],
  ]) {
    assert.throws(
      () => splitBatch(verifiedBatch(ids), splitOptions),
      /differ only in case, so a case-insensitive file system would keep one/u,
    )
  }
  assert.equal(splitBatch(verifiedBatch(['Api', 'apis']), splitOptions).files.size, 5)
  assert.equal(artifactPath('api', 'verification'), 'verifications/api.json')
  assert.equal(artifactPath('api.verification', 'extraction'), 'projections/api.verification.json')
})

test("an artifact is checked against the Action's limits and a destination's before anything is uploaded", () => {
  // The writer's limits are the CLI's: a manifest of 60 failures with every diagnostic at its bound exceeds 1 MiB.
  const failure = index => ({
    id: `p${index}`,
    status: 'error',
    diagnostics: Array.from({length: 20}, () => ({severity: 'error', code: 'X', path: 'p'.repeat(1024), message: 'm'.repeat(4096)})),
  })
  const failures = {
    format: 'projections.batch',
    version: 0,
    operation: 'show',
    failed: 60,
    results: Array.from({length: 60}, (_, index) => failure(index)),
  }
  assert.equal(writerProfile.manifestBytes, 1024 * 1024)
  assert.throws(
    () => splitBatch(failures, splitOptions),
    /exceeds what the Action writes: The manifest, projections\.artifact\.json, is \d+ bytes, more than 1 MiB/u,
  )

  // A destination that takes fewer files, a smaller verification and a smaller total names each limit it exceeds.
  const limits = {
    projections: 60,
    files: 4,
    manifestBytes: 256 * 1024,
    documentBytes: {extraction: 8 * 1024 * 1024, verification: 100},
    totalBytes: 600,
  }
  const batch = verifiedBatch(['api', 'api.verification'])
  const {manifest, files} = splitBatch(batch, splitOptions)
  assert.deepEqual(artifactProblems(manifest, files, limits), [
    'The number of files is 5, more than 4',
    `The verification of api, verifications/api.json, is ${files.get('verifications/api.json').length} bytes, more than 100 bytes`,
    `The verification of api.verification, verifications/api.verification.json, is ${files.get('verifications/api.verification.json').length} bytes, more than 100 bytes`,
    `The total size of its files is ${[...files.values()].reduce((sum, bytes) => sum + bytes.length, 0)} bytes, more than 600 bytes`,
  ])
  assert.throws(
    () => splitBatch(batch, {...splitOptions, profile: {name: 'destination.json', limits}}),
    /exceeds the artifact profile destination\.json, so it isn't uploaded: The number of files is 5, more than 4; /u,
  )
  // Within the destination's limits, the same artifact is written.
  const roomy = {...limits, files: 5, documentBytes: {...limits.documentBytes, verification: 200}, totalBytes: undefined}
  assert.deepEqual(splitBatch(batch, {...splitOptions, profile: {name: 'destination.json', limits: roomy}}).manifest, manifest)

  // A profile file is read whole, or refused.
  const directory = mkdtempSync(path.join(tmpdir(), 'projections-profile-'))
  const file = path.join(directory, 'profile.json')
  writeFileSync(file, JSON.stringify(limits))
  assert.deepEqual(readProfile(file), limits)
  writeFileSync(file, JSON.stringify({...limits, documentBytes: {extraction: 1}}))
  assert.throws(() => readProfile(file), /must give positive whole numbers/u)
  assert.throws(() => readProfile(path.join(directory, 'missing.json')), /couldn't be read/u)
})

test('the summary lists each extraction, escapes repository text and fits the limit', () => {
  const entity = (id, label) => ({id, kind: 'service', label})
  const manifest = {
    repository: {owner: 'octo-org', name: 'delivery'},
    subject: {kind: 'pull-request', number: 7, base: repeatedSha('a'), head: repeatedSha('b'), revision: repeatedSha('e')},
    run: {id: 10},
    trust: true,
    projections: [
      {id: 'services', status: 'extracted', path: 'projections/services.json', notices: ['Read by @octocat <img src=x>']},
      {id: 'workflow', status: 'extracted', path: 'projections/workflow.json'},
      {
        id: 'flags',
        status: 'error',
        title: 'Flags *now* [link](https://x.invalid)',
        diagnostics: [{severity: 'error', code: 'RUNNER_ERROR', path: '', message: `@octocat broke ${'x'.repeat(600)}`}],
      },
    ],
  }
  const documents = new Map([
    [
      'services',
      {
        projection: {id: 'services', title: 'Services'},
        provenance: {configuration: {declared: ['rewrite.yml'], files: [{path: 'rewrite.yml', sha256: 'a'.repeat(64)}]}},
        extraction: {
          entities: [entity('orders', 'Orders'), entity('payments', 'Payments'), entity('cache', 'Cache')],
          relationships: [{id: 'orders->payments', kind: 'calls', from: 'orders', to: 'payments'}],
        },
      },
    ],
    // What it describes isn't at this commit.
    [
      'workflow',
      {projection: {id: 'workflow'}, extraction: {entities: [], relationships: [], missingInputs: ['.github/workflows/ci.yml']}},
    ],
  ])
  const text = summaryMarkdown(manifest, documents)
  assert.match(text, /^### Projections\n\nProjected \x60eeeeeee\x60 \(the merge commit of pull request #7\): 2 extracted, 1 failed\./u)
  assert.match(text, /\| \x60services\x60 \| Extracted: 3 entities, 1 relationship \|/u)
  assert.match(text, /\| \x60workflow\x60 \| Extracted: not at this revision \|/u)
  assert.match(text, /\| \x60flags\x60 \| Failed \|/u)
  assert.match(
    text,
    /<details><summary><strong>Services<\/strong> \(<code>services<\/code>\): extracted, 3 entities, 1 relationship<\/summary>/u,
  )
  assert.match(text, /^> Read by @\u2060octocat \\<img src=x\\>$/mu)
  // Its configuration, so a reviewer knows a comparison attributes changes to it.
  assert.match(
    text,
    /^- Configured by \x60rewrite\.yml\x60: when a pull request changes it, a comparison says its changes may come from it rather than from the code\.$/mu,
  )
  assert.doesNotMatch(text, /Configured by[^\n]*workflow/u)
  assert.match(text, /<strong>Flags \*now\* \[link\]\(https:\/\/x\.invalid\)<\/strong> \(<code>flags<\/code>\): failed<\/summary>/u)
  assert.match(text, /- \x60RUNNER_ERROR\x60: @\u2060octocat broke x+/u)
  assert.match(text, /extractors that run repository code were trusted/u)
  assert.doesNotMatch(text, /@octocat/u)
  // Details that don't fit are left out, never cut mid-way.
  const short = summaryMarkdown(manifest, documents, {limit: 1400})
  assert.ok(Buffer.byteLength(short) <= 1400, String(Buffer.byteLength(short)))
  assert.match(short, /The details of 1 projection didn't fit here\./u)
  assert.match(short, /\| \x60flags\x60 \| Failed \|/u)
  // A push links its hosted view by commit.
  const push = summaryMarkdown({...manifest, subject: {kind: 'push', ref: 'refs/heads/main', revision: repeatedSha('d')}}, documents, {
    hostedUrl: 'https://projections.example',
  })
  assert.match(
    push,
    /Projected \x60ddddddd\x60 \(\x60refs\/heads\/main\x60\): 2 extracted, 1 failed\. \[View them on projections\.example\]\(https:\/\/projections\.example\/octo-org\/delivery\/commit\/d{40}\)\./u,
  )
  // A repository that defines no projections is pointed at explore and init.
  const none = summaryMarkdown({...manifest, projections: []}, new Map())
  assert.match(none, /of pull request #7\): no projections defined\./u)
  assert.doesNotMatch(none, /projections compare --ci/u)
  assert.match(none, /with \x60projections explore\x60, or make one with \x60projections init <id>\x60\./u)
})

function git(cwd, ...args) {
  const result = spawnSync('git', args, {cwd, encoding: 'utf8'})
  assert.equal(result.status, 0, result.stderr)
  return result.stdout.trim()
}
/** Writes projection `id`'s definition in its folder, `.github/projections/<id>/projection.json`. */
function define(repo, id, definition) {
  mkdirSync(path.join(repo, '.github/projections', id), {recursive: true})
  writeFileSync(path.join(repo, '.github/projections', id, 'projection.json'), JSON.stringify(definition))
}
function repository() {
  const directory = mkdtempSync(path.join(tmpdir(), 'projections-action-'))
  const repo = path.join(directory, 'repo')
  mkdirSync(path.join(repo, '.github/projections'), {recursive: true})
  git(repo, 'init', '-q', '-b', 'main')
  git(repo, 'config', 'user.email', 'test@example.com')
  git(repo, 'config', 'user.name', 'Test')
  writeFileSync(path.join(repo, 'README.md'), '# Delivery\n')
  define(repo, 'files', {id: 'files', title: 'Files', extractor: 'repository-map', renderer: 'file-packing'})
  // A command extractor runs repository code, so without --trust it is a per-projection failure.
  define(repo, 'flags', {id: 'flags', title: 'Feature flags', extractor: {command: ['python3', 'flags.py']}, renderer: 'graph'})
  git(repo, 'add', '-A')
  git(repo, 'commit', '-qm', 'base')
  const base = git(repo, 'rev-parse', 'HEAD')
  git(repo, 'checkout', '-qb', 'feature')
  mkdirSync(path.join(repo, 'src'))
  writeFileSync(path.join(repo, 'src/delivery.ts'), 'export const delivery = true\n')
  git(repo, 'add', '-A')
  git(repo, 'commit', '-qm', 'head')
  return {directory, repo, base, head: git(repo, 'rev-parse', 'HEAD')}
}
function collect(directory, repo, eventName, event, ref = 'refs/pull/7/merge', extra = {}) {
  const eventPath = path.join(directory, 'event.json')
  const outputs = path.join(directory, 'outputs.txt')
  writeFileSync(eventPath, JSON.stringify(event))
  writeFileSync(outputs, '')
  const result = spawnSync(process.execPath, [fileURLToPath(new URL('../src/collect.mjs', import.meta.url))], {
    encoding: 'utf8',
    env: {
      PATH: process.env.PATH,
      RUNNER_TEMP: directory,
      PROJECTIONS_CLI: cli,
      INPUT_TRUST: 'false',
      INPUT_WORKING_DIRECTORY: repo,
      GITHUB_EVENT_NAME: eventName,
      GITHUB_EVENT_PATH: eventPath,
      GITHUB_REF: ref,
      GITHUB_OUTPUT: outputs,
      GITHUB_STEP_SUMMARY: path.join(directory, 'summary.md'),
      GITHUB_REPOSITORY: 'octo-org/delivery',
      GITHUB_REPOSITORY_ID: '42',
      GITHUB_RUN_ID: '1001',
      GITHUB_RUN_ATTEMPT: '1',
      ACTION_REPOSITORY: 'githubnext/projections',
      ACTION_REF: 'v0',
      PROJECTIONS_CACHE_DIR: path.join(directory, 'cache'),
      ...extra,
    },
  })
  assert.equal(result.status, 0, result.stderr + result.stdout)
  return {
    stdout: result.stdout,
    outputs: Object.fromEntries(
      readFileSync(outputs, 'utf8')
        .trim()
        .split('\n')
        .map(line => line.split(/=(.*)/su).slice(0, 2)),
    ),
  }
}

test('the collect script shows every projection of a pushed commit', () => {
  const {directory, repo, head} = repository()
  const {outputs} = collect(directory, repo, 'push', {after: head}, 'refs/heads/feature')
  const manifest = JSON.parse(readFileSync(outputs.manifest, 'utf8'))
  assert.equal(validateManifest(manifest), true)
  assert.deepEqual(manifest.subject, {kind: 'push', ref: 'refs/heads/feature', revision: head})
  assert.deepEqual(
    manifest.projections.map(value => [value.id, value.status]),
    [
      ['files', 'extracted'],
      ['flags', 'error'],
    ],
  )
  const extraction = JSON.parse(readFileSync(path.join(outputs.directory, manifest.projections[0].path), 'utf8'))
  assert.equal(extraction.provenance.revision.commit, head)
})

test('the CLI reuses every extraction of the artifact the collect script writes, whatever the IDs and verifications', () => {
  const {directory, repo} = repository()
  // A projection's verification and another's extraction once shared a path; IDs past 87 characters overflowed it.
  const ids = ['api', 'api.verification', 'x'.repeat(87), 'y'.repeat(88), 'z'.repeat(100)]
  const rules =
    'format: projections.rules\nversion: 0\nrules:\n  - id: readme-alone\n    description: Nothing reaches the README.\n    enforcement: advisory\n    never:\n      select: {to: {name: README.md}}\n      reach: direct\n'
  for (const id of ids) {
    define(repo, id, {id, title: id, extractor: 'repository-map', renderer: 'tree'})
    writeFileSync(path.join(repo, '.github/projections', id, 'rules.yaml'), rules)
  }
  git(repo, 'add', '-A')
  git(repo, 'commit', '-qm', 'rules')
  const commit = git(repo, 'rev-parse', 'HEAD')
  const {outputs} = collect(directory, repo, 'push', {after: commit}, 'refs/heads/feature')
  const manifest = JSON.parse(readFileSync(outputs.manifest, 'utf8'))
  assert.equal(validateManifest(manifest), true, JSON.stringify(validateManifest.errors))
  // The repository's own `files` (no rules) and `flags` (not trusted) are there too.
  const ruled = manifest.projections.filter(entry => ids.includes(entry.id))
  assert.deepEqual(
    ruled.map(entry => [entry.id, entry.status, entry.verification?.path]).toSorted(),
    ids.map(id => [id, 'extracted', `verifications/${id}.json`]).toSorted(),
  )
  // Every document the manifest lists is a file of the artifact, and nothing else is.
  const listed = manifest.projections.flatMap(entry => [entry.path, entry.verification?.path].filter(Boolean))
  const written = ['projections', 'verifications'].flatMap(folder =>
    readdirSync(path.join(outputs.directory, folder)).map(file => `${folder}/${file}`),
  )
  assert.deepEqual(written.toSorted(), listed.toSorted())

  const result = path.join(directory, 'reused.json')
  const reuse = spawnSync(
    cli,
    ['-C', repo, 'show', '--all', commit, '--artifact', outputs.directory, '--json', '--output', result, '--no-cache'],
    {
      encoding: 'utf8',
      env: {...process.env, PROJECTIONS_CACHE_DIR: path.join(directory, 'empty-cache')},
    },
  )
  // `flags` fails again, untrusted; every extraction the artifact holds is reused, not extracted again.
  assert.ok(existsSync(result), reuse.stderr)
  const reused = JSON.parse(readFileSync(result, 'utf8')).results.filter(item => item.status === 'extracted')
  assert.deepEqual(reused.map(item => item.id).toSorted(), ['files', ...ids].toSorted())
  for (const item of reused) assert.equal(item.extraction.provenance.execution.source, 'ci', item.id)
})

test('with sarif, the collect script has the CLI write SARIF for code scanning, except for a fork', () => {
  const {directory, repo, head} = repository()
  const {outputs} = collect(directory, repo, 'push', {after: head}, 'refs/heads/feature', {INPUT_SARIF: 'true'})
  assert.equal(outputs.sarif, path.join(directory, 'projections-run', 'projections.sarif'))
  const log = JSON.parse(readFileSync(outputs.sarif, 'utf8'))
  assert.equal(log.version, '2.1.0')
  assert.equal(log.runs[0].tool.driver.name, 'Projections')
  const fork = {pull_request: {number: 7, base: {sha: head}, head: {sha: head, repo: {full_name: 'fork/delivery'}}}}
  const forked = collect(directory, repo, 'pull_request', fork, 'refs/pull/7/merge', {INPUT_SARIF: 'true', GITHUB_SHA: head})
  assert.equal(forked.outputs.sarif, '')
})

test(
  'with sarif, a CLI that writes the batch but no SARIF fails the step rather than annotating instead',
  {skip: process.platform === 'win32' && 'Stands in for the CLI with a /bin/sh script'},
  () => {
    const {directory, repo, head} = repository()
    const batch = path.join(directory, 'stand-in-batch.json')
    writeFileSync(batch, JSON.stringify({format: 'projections.batch', version: 0, operation: 'show', failed: 0, results: []}))
    const standIn = path.join(directory, 'projections')
    // Copies the batch to --output and ignores --sarif.
    writeFileSync(standIn, `#!/bin/sh\nwhile [ $# -gt 0 ]; do if [ "$1" = --output ]; then cp '${batch}' "$2"; fi; shift; done\n`)
    chmodSync(standIn, 0o755)
    const eventPath = path.join(directory, 'event.json')
    writeFileSync(eventPath, JSON.stringify({after: head}))
    const result = spawnSync(process.execPath, [fileURLToPath(new URL('../src/collect.mjs', import.meta.url))], {
      encoding: 'utf8',
      env: {
        PATH: process.env.PATH,
        RUNNER_TEMP: directory,
        PROJECTIONS_CLI: standIn,
        INPUT_WORKING_DIRECTORY: repo,
        INPUT_SARIF: 'true',
        GITHUB_EVENT_NAME: 'push',
        GITHUB_EVENT_PATH: eventPath,
        GITHUB_REF: 'refs/heads/feature',
        GITHUB_REPOSITORY: 'octo-org/delivery',
      },
    })
    assert.notEqual(result.status, 0)
    assert.match(result.stderr, /sarif: true, but the Projections CLI wrote no SARIF/u)
  },
)

// gh stand-ins are /bin/sh scripts; on Windows a process finds only gh.exe, which a script can't stand in for.
const ghStandIn = {skip: process.platform === 'win32' && 'Stands in for gh with a /bin/sh script'}

test('the collect script projects only the merge commit a pull request job checked out, in place with its build output', () => {
  const {directory, repo, base} = repository()
  // A projection that reads what an earlier step of the job built, which Git ignores.
  git(repo, 'checkout', '-q', 'feature')
  writeFileSync(path.join(repo, '.gitignore'), 'build/\n')
  define(repo, 'flags', {
    id: 'flags',
    extractor: {
      command: [
        process.execPath,
        '-e',
        `const fs = require('fs'), request = JSON.parse(fs.readFileSync(0, 'utf8'))
           const flag = fs.readFileSync(require('path').join(request.repository.checkout, 'build/flag.txt'), 'utf8').trim()
           process.stdout.write(JSON.stringify({protocolVersion: 0, schema: 'graph/v0', entities: [{id: flag, kind: 'flag', label: flag}], relationships: []}))`,
      ],
    },
    renderer: 'graph',
  })
  // A projection of data tables a recipe step writes, which this job skipped: its build outputs aren't produced.
  define(repo, 'tables', {
    id: 'tables',
    extractor: {command: [process.execPath, '-e', 'process.exit(9)']},
    renderer: 'graph',
    execution: {buildOutputs: ['build/tables/*.csv']},
  })
  git(repo, 'add', '-A')
  git(repo, 'commit', '-qm', 'flags from the build')
  const head = git(repo, 'rev-parse', 'HEAD')
  // GitHub's merge commit (refs/pull/7/merge): the pull request applied to its base, which the job checks out and builds.
  git(repo, 'checkout', '-q', '--detach', base)
  git(repo, 'merge', '-q', '--no-ff', '--no-edit', head)
  const merge = git(repo, 'rev-parse', 'HEAD')
  mkdirSync(path.join(repo, 'build'))
  writeFileSync(path.join(repo, 'build/flag.txt'), 'built-here\n')
  const {outputs, stdout} = collect(
    directory,
    repo,
    'pull_request',
    {pull_request: {number: 7, base: {sha: base}, head: {sha: head}}},
    undefined,
    {
      GITHUB_SHA: merge,
      INPUT_TRUST: 'true',
    },
  )
  const manifest = JSON.parse(readFileSync(outputs.manifest, 'utf8'))
  assert.equal(validateManifest(manifest), true, JSON.stringify(validateManifest.errors))
  assert.deepEqual(manifest.subject, {kind: 'pull-request', number: 7, base, head, revision: merge})
  assert.equal(outputs['pull-request'], '7')
  assert.deepEqual(
    manifest.projections.map(value => [value.id, value.status]),
    [
      ['files', 'extracted'],
      ['flags', 'extracted'],
      ['tables', 'not-produced'],
    ],
  )
  // Not produced is reported, as a warning, and isn't a failure.
  assert.equal(outputs.failed, '0')
  assert.equal(outputs['not-produced'], '1')
  assert.equal(manifest.projections[2].diagnostics[0].code, 'BUILD_OUTPUTS_UNAVAILABLE')
  assert.match(stdout, /::warning title=Projection tables::BUILD_OUTPUTS_UNAVAILABLE: .*build\/tables\/\*\.csv/u)
  const read = id => JSON.parse(readFileSync(path.join(outputs.directory, `projections/${id}.json`), 'utf8'))
  // Only the merge commit: no merge base and no head side.
  for (const id of ['files', 'flags']) {
    assert.equal(read(id).format, 'projections.extraction')
    assert.equal(read(id).provenance.revision.commit, merge)
  }
  assert.match(JSON.stringify(read('files').extraction), /delivery\.ts/u)
  assert.equal(read('flags').provenance.execution.source, 'local-in-place')
  assert.deepEqual(
    read('flags').extraction.entities.map(entity => entity.id),
    ['built-here'],
  )
  const summary = path.join(directory, 'summary.md')
  const written = spawnSync(process.execPath, [fileURLToPath(new URL('../src/summary.mjs', import.meta.url))], {
    encoding: 'utf8',
    env: {PATH: process.env.PATH, PROJECTIONS_MANIFEST: outputs.manifest, GITHUB_STEP_SUMMARY: summary, INPUT_HOSTED_URL: ''},
  })
  assert.equal(written.status, 0, written.stderr)
  const text = readFileSync(summary, 'utf8')
  assert.match(text, /Projected \x60[0-9a-f]{7}\x60 \(the merge commit of pull request #7\): 2 extracted, 1 not produced\./u)
  assert.match(text, /\| \x60tables\x60 \| Not produced \|/u)
})

test('no Git command runs and no other run is looked up: collect projects GITHUB_SHA', ghStandIn, () => {
  const directory = mkdtempSync(path.join(tmpdir(), 'projections-pure-'))
  const bin = path.join(directory, 'bin')
  mkdirSync(bin)
  const log = path.join(directory, 'commands.log')
  writeFileSync(log, '')
  // git and gh fail, and record that something called them.
  for (const name of ['git', 'gh']) {
    writeFileSync(path.join(bin, name), `#!/bin/sh\necho "${name} $*" >> '${log}'\nexit 1\n`)
    chmodSync(path.join(bin, name), 0o755)
  }
  // A stand-in CLI: it records its arguments and writes a one-projection show batch.
  const fakeCli = path.join(bin, 'projections')
  writeFileSync(
    fakeCli,
    `#!${process.execPath}
const fs = require('node:fs')
const args = process.argv.slice(2)
fs.appendFileSync(${JSON.stringify(log)}, 'projections ' + JSON.stringify(args) + '\\n')
if (args[0] === '--version') console.log('projections 0.0.0')
else fs.writeFileSync(args[args.indexOf('--output') + 1], JSON.stringify({format: 'projections.batch', version: 0, operation: 'show', failed: 0,
  results: [{id: 'files', status: 'extracted', extraction: {format: 'projections.extraction'}}]}))
`,
  )
  chmodSync(fakeCli, 0o755)
  // Not even a Git repository: the step reads only what's on disk.
  const checkout = path.join(directory, 'checkout')
  mkdirSync(checkout)
  const event = {pull_request: {number: 7, base: {sha: repeatedSha('a')}, head: {sha: repeatedSha('b')}}}
  const environment = {PATH: `${bin}${path.delimiter}${process.env.PATH}`, PROJECTIONS_CLI: fakeCli, GITHUB_SHA: repeatedSha('e')}
  const commands = () => readFileSync(log, 'utf8').trim().split('\n').filter(Boolean)
  const runScript = (script, extra) => {
    const eventPath = path.join(directory, 'event.json')
    writeFileSync(eventPath, JSON.stringify(event))
    writeFileSync(path.join(directory, 'outputs.txt'), '')
    return spawnSync(process.execPath, [fileURLToPath(new URL(`../src/${script}`, import.meta.url))], {
      encoding: 'utf8',
      env: {
        ...environment,
        RUNNER_TEMP: directory,
        INPUT_WORKING_DIRECTORY: checkout,
        GITHUB_EVENT_NAME: 'pull_request',
        GITHUB_EVENT_PATH: eventPath,
        GITHUB_REF: 'refs/pull/7/merge',
        GITHUB_OUTPUT: path.join(directory, 'outputs.txt'),
        GITHUB_REPOSITORY: 'octo-org/delivery',
        GITHUB_WORKFLOW_REF: 'octo-org/delivery/.github/workflows/ci.yml@refs/pull/7/merge',
        ...extra,
      },
    })
  }

  const {outputs} = collect(directory, checkout, 'pull_request', event, undefined, environment)
  const [run, version] = commands()
  assert.equal(commands().length, 2, commands().join('\n'))
  assert.deepEqual(JSON.parse(run.slice('projections '.length)), [
    '-C',
    checkout,
    'show',
    '--all',
    repeatedSha('e'),
    '--json',
    '--output',
    path.join(directory, 'projections-run', 'batch.json'),
    '--in-place',
  ])
  assert.equal(version, 'projections ["--version"]')
  const manifest = JSON.parse(readFileSync(outputs.manifest, 'utf8'))
  assert.equal(validateManifest(manifest), true, JSON.stringify(validateManifest.errors))
  assert.deepEqual(manifest.subject, {
    kind: 'pull-request',
    number: 7,
    base: repeatedSha('a'),
    head: repeatedSha('b'),
    revision: repeatedSha('e'),
  })

  // A push projects the pushed commit, also without Git.
  writeFileSync(log, '')
  collect(directory, checkout, 'push', {after: repeatedSha('d')}, 'refs/heads/main', environment)
  assert.deepEqual(
    commands().map(line => line.split(' ')[0]),
    ['projections', 'projections'],
  )

  // An input that once asked for a comparison changes nothing.
  writeFileSync(log, '')
  const compared = runScript('collect.mjs', {INPUT_COMPARE: 'true', PROJECTIONS_BASE_ARTIFACT: directory})
  assert.equal(compared.status, 0, compared.stderr)
  assert.deepEqual(
    commands().map(line => line.split(' ')[0]),
    ['projections', 'projections'],
  )
})

/**
 * Runs install.mjs with a fake `gh` and `curl` on PATH. gh logs each call's arguments, the token and host in its
 * environment; it answers only `attestation verify --bundle`, the one call the install makes, with a certificate naming
 * the `FAKE_SIGNER` workflow (release-approval.yml) and `FAKE_REPOSITORY_ID`, or exits with `FAKE_BUNDLE_STATUS`. curl
 * logs each URL (and whether it could carry a credential), answers from `routes`, or can't resolve the host with
 * `FAKE_UNREACHABLE`. Both log the directory they run in and their whole environment to `runs()`. gh gets only the
 * environment the install gives it, so both read their `FAKE_*` settings from a file.
 */
function installFixture() {
  const directory = mkdtempSync(path.join(tmpdir(), 'projections-install-'))
  const bin = path.join(directory, 'bin')
  mkdirSync(bin)
  const log = path.join(directory, 'gh.log')
  const fetches = path.join(directory, 'fetch.log')
  const runs = path.join(directory, 'runs.log')
  const fakeSettings = path.join(directory, 'fake.env')
  const fakeJson = path.join(directory, 'fake.json')
  const asset = releaseAsset(process.platform === 'darwin' ? 'macOS' : 'Linux', process.arch === 'arm64' ? 'ARM64' : 'X64')
  const cliDirectory = path.join(directory, 'projections-cli')
  writeFileSync(
    path.join(bin, 'gh'),
    `#!/bin/sh
. "${fakeSettings}"
echo "$@ | token=[$GH_TOKEN$GITHUB_TOKEN$GH_ENTERPRISE_TOKEN$GITHUB_ENTERPRISE_TOKEN] host=[$GH_HOST]" >> "${log}"
{ echo "gh cwd=$(pwd -P) config-entries=$(ls -A "$GH_CONFIG_DIR" | wc -l | tr -d ' ')"; env; echo '---'; } >> "${runs}"
case " $* " in *" attestation verify "*" --bundle "*) ;; *) echo "unexpected gh call: $*" >&2; exit 99;; esac
previous=; for arg in "$@"; do case "$previous" in --repo) repo=$arg;; --source-ref) ref=$arg;; esac; previous=$arg; done
signer="https://github.com/\${FAKE_SAN_REPOSITORY:-$repo}/.github/workflows/\${FAKE_SIGNER:-release-approval.yml}@$ref"
[ "\${FAKE_BUNDLE_STATUS:-0}" = 0 ] && echo '[{"verificationResult":{"signature":{"certificate":{"issuer":"https://token.actions.githubusercontent.com","subjectAlternativeName":"'"$signer"'","sourceRepositoryRef":"'"$ref"'","sourceRepositoryIdentifier":"'"\${FAKE_REPOSITORY_ID:-1457238537}"'"}}}}]'
exit "\${FAKE_BUNDLE_STATUS:-0}"
`,
  )
  chmodSync(path.join(bin, 'gh'), 0o755)
  writeFileSync(
    path.join(bin, 'curl'),
    `#!${process.execPath}
const {appendFileSync, readFileSync, writeFileSync} = require('node:fs')
const fake = JSON.parse(readFileSync(${JSON.stringify(fakeJson)}, 'utf8'))
const args = process.argv.slice(2)
const url = args.at(-1)
// Without --disable first, curl reads the runner's .curlrc, which can add credentials of its own.
const authorized = args[0] !== '--disable' || args.some((arg, index) => (args[index - 1] === '--header' && /^authorization:/iu.test(arg)) || ['--user', '--netrc', '--oauth2-bearer'].includes(arg))
appendFileSync(${JSON.stringify(fetches)}, (authorized ? 'authorized ' : '') + url + '\\n')
const env = Object.entries(process.env).map(([name, value]) => name + '=' + String(value).replaceAll('\\n', ' ')).join('\\n')
appendFileSync(${JSON.stringify(runs)}, 'curl cwd=' + process.cwd() + '\\n' + env + '\\n---\\n')
if (fake.FAKE_UNREACHABLE) {
  process.stderr.write('curl: (6) Could not resolve host: github.com\\n')
  process.exit(6)
}
const route = JSON.parse(fake.FAKE_ROUTES ?? '{}')[url]
const output = args[args.indexOf('--output') + 1]
writeFileSync(output, route ? (route.file ? readFileSync(route.file) : JSON.stringify(route.json)) : 'Not Found')
process.stdout.write(String(route ? (route.status ?? 200) : 404) + (route?.redirect ? ' ' + route.redirect : ''))
`,
  )
  chmodSync(path.join(bin, 'curl'), 0o755)
  const digest = sha256(readFileSync(cli))
  const sums = path.join(directory, 'sums')
  writeFileSync(sums, `${digest}  ${asset}\n`)
  const bundle = {mediaType: 'application/vnd.dev.sigstore.bundle.v0.3+json'}
  const release = (source, tag) => `https://github.com/${source}/releases/download/${tag}`
  const routes = (tag, source = 'githubnext/projections') => ({
    [`https://github.com/${source}/releases/latest`]: {
      status: 302,
      redirect: `https://github.com/${source}/releases/tag/${tag}`,
      json: '',
    },
    [`${release(source, tag)}/${asset}`]: {file: cli},
    [`${release(source, tag)}/${asset}.sha256`]: {file: sums},
    [`${release(source, tag)}/${asset}.sigstore.json`]: {json: bundle},
  })
  // The three downloads of release `tag`, in order.
  const downloads = (tag, source = 'githubnext/projections') =>
    ['', '.sha256', '.sigstore.json'].map(suffix => `${release(source, tag)}/${asset}${suffix}`)
  // The Action's own checkout, at v0.8.0 (what @v0 installs, and the oldest release latest may be): the install runs
  // from it, as on a runner, and reads its version from the package.json beside its scripts.
  const actionPath = path.join(directory, 'action')
  const actionPackage = path.join(actionPath, 'packages/integrations/github-action')
  cpSync(fileURLToPath(new URL('../src', import.meta.url)), path.join(actionPackage, 'src'), {recursive: true})
  mkdirSync(path.join(actionPath, 'packages/integrations/github-action'), {recursive: true})
  const setActionVersion = version => writeFileSync(path.join(actionPackage, 'package.json'), JSON.stringify({version}))
  const read = file => (existsSync(file) ? readFileSync(file, 'utf8').trim().split('\n').filter(Boolean) : [])
  const quoted = value => `'${String(value).replaceAll("'", `'\\''`)}'`
  return {
    actionPath,
    asset,
    directory,
    downloads,
    file: path.join(cliDirectory, asset),
    calls: () => read(log),
    fetched: () => read(fetches),
    // Each gh or curl run: what ran, the directory it ran in and its environment.
    runs: () =>
      (existsSync(runs) ? readFileSync(runs, 'utf8') : '')
        .split('---\n')
        .filter(Boolean)
        .map(entry => {
          const [heading, ...variables] = entry.trim().split('\n')
          const [, command, cwd, entries] = /^(\w+) cwd=(\S+)(?: config-entries=(\d+))?$/u.exec(heading)
          const env = Object.fromEntries(variables.map(line => [line.slice(0, line.indexOf('=')), line.slice(line.indexOf('=') + 1)]))
          return {command, cwd, configEntries: entries && Number(entries), env}
        }),
    outputs: () => (existsSync(path.join(directory, 'outputs')) ? readFileSync(path.join(directory, 'outputs'), 'utf8') : ''),
    routes,
    install: (extra, tag = 'v0.7.0', {cwd, actionVersion = '0.8.0'} = {}) => {
      setActionVersion(actionVersion)
      for (const file of [log, fetches, runs, path.join(directory, 'outputs')]) writeFileSync(file, '')
      const env = {
        PATH: `${bin}:${process.env.PATH}`,
        RUNNER_TEMP: directory,
        RUNNER_OS: process.platform === 'darwin' ? 'macOS' : 'Linux',
        RUNNER_ARCH: process.arch === 'arm64' ? 'ARM64' : 'X64',
        ACTION_REF: 'v0.7.0',
        ACTION_REPOSITORY: 'githubnext/projections',
        GITHUB_OUTPUT: path.join(directory, 'outputs'),
        GITHUB_SERVER_URL: 'https://github.com',
        GITHUB_API_URL: 'https://api.github.com',
        GH_TOKEN: 'job-token',
        GITHUB_TOKEN: 'job-token',
        FAKE_ROUTES: JSON.stringify(routes(tag)),
        ...extra,
      }
      const settings = Object.entries(env).filter(([name]) => name.startsWith('FAKE_'))
      writeFileSync(fakeSettings, settings.map(([name, value]) => `${name}=${quoted(value)}\n`).join(''))
      writeFileSync(fakeJson, JSON.stringify(Object.fromEntries(settings)))
      return spawnSync(process.execPath, [path.join(actionPackage, 'src/install.mjs')], {encoding: 'utf8', cwd, env})
    },
    cliDirectory,
  }
}

// Every variable a GitHub token is read from: none reaches anything the install runs.
const tokenNames = ['GH_TOKEN', 'GITHUB_TOKEN', 'GH_ENTERPRISE_TOKEN', 'GITHUB_ENTERPRISE_TOKEN']
// Where the job runs: the install takes the same route from each, and sends a token from none.
const hosts = {
  'github.com': {},
  'GitHub Enterprise Cloud with data residency': {
    GITHUB_SERVER_URL: 'https://octo-corp.ghe.com',
    GITHUB_API_URL: 'https://api.octo-corp.ghe.com',
    GH_TOKEN: 'ghe-token',
    GITHUB_TOKEN: 'ghe-token',
  },
  'GitHub Enterprise Server': {
    GITHUB_SERVER_URL: 'https://github.example.com',
    GITHUB_API_URL: 'https://github.example.com/api/v3',
    GH_ENTERPRISE_TOKEN: 'ghes-token',
  },
  'no token': {GH_TOKEN: '', GITHUB_TOKEN: ''},
}

test('every host installs the same way: the release, its checksum and its bundle, verified with no token', ghStandIn, () => {
  const fixture = installFixture()
  const {asset, cliDirectory, downloads, file} = fixture
  // Pinned to the approved job's workflow and the installed tag's release, beyond the repository's name.
  const verify = (tag, source = 'githubnext/projections') =>
    `attestation verify ${file} --repo ${source} --cert-identity-regex ${releaseSignerPattern(source, tag)} --source-ref refs/tags/${tag} --bundle ${path.join(cliDirectory, `${asset}.sigstore.json`)} --format json | token=[] host=[github.com]`
  for (const [host, extra] of Object.entries(hosts)) {
    const installed = fixture.install(extra)
    assert.equal(installed.status, 0, `${host}: ${installed.stderr}`)
    assert.deepEqual(fixture.calls(), [verify('v0.7.0')], host)
    assert.deepEqual(fixture.fetched(), downloads('v0.7.0'), host)
    assert.ok(fixture.outputs().includes(`cli-version=projections ${cliVersion}\n`), host)
    assert.match(
      installed.stdout,
      /signed by https:\/\/github\.com\/githubnext\/projections\/\.github\/workflows\/release-approval\.yml@refs\/tags\/v0\.7\.0 in repository githubnext\/projections \(ID 1457238537\)/u,
    )
    // The path later steps run it from, which the project command's cli-path output names.
    assert.ok(fixture.outputs().includes(`cli-path=${path.join(cliDirectory, 'bin', 'projections')}\n`), host)
  }
  // A workflow's GH_HOST changes nothing: gh verifies for github.com.
  assert.equal(fixture.install({GH_HOST: 'octo-corp.ghe.com'}).status, 0)
  assert.deepEqual(fixture.calls(), [verify('v0.7.0')])

  // @v0 is the Action's own version, read from its checkout.
  const major = fixture.install({ACTION_REF: 'v0', GITHUB_ACTION_PATH: fixture.actionPath}, 'v0.8.0')
  assert.equal(major.status, 0, major.stderr)
  assert.match(major.stdout, /v0 is v0\.8\.0, the Action's own version/u)
  assert.deepEqual(fixture.calls(), [verify('v0.8.0')])
  assert.deepEqual(fixture.fetched(), downloads('v0.8.0'))
  // A major tag the checkout can't tell (an explicit v0 on an Action pinned elsewhere, or an Action from another
  // repository) fails before any request, rather than list releases, and says exactly what to set instead.
  const leaveEmpty = /Leave version empty to install the Action's own release, or set it to an exact release tag \(vX\.Y\.Z\) or to latest/u
  const setTag = /Set version to an exact release tag \(vX\.Y\.Z\) or to latest/u
  for (const [extra, reason, advice] of [
    [
      {INPUT_VERSION: 'v0', ACTION_REF: 'main'},
      /v0 is read from the Action's own release, but the Action runs from main, not v0/u,
      leaveEmpty,
    ],
    [{INPUT_VERSION: 'v0', ACTION_REF: 'v0.7.0'}, /the Action runs from v0\.7\.0, not v0/u, leaveEmpty],
    [
      {ACTION_REF: 'v0', ACTION_REPOSITORY: 'octo-org/projections-fork'},
      /the Action comes from octo-org\/projections-fork, not githubnext\/projections/u,
      setTag,
    ],
    [{INPUT_VERSION: 'v0', ACTION_REPOSITORY: 'octo-org/projections-fork'}, /not githubnext\/projections/u, setTag],
  ]) {
    const failed = fixture.install(extra)
    assert.notEqual(failed.status, 0)
    assert.match(failed.stderr, reason)
    assert.match(failed.stderr, advice)
    assert.deepEqual(fixture.fetched(), [])
  }

  // latest, and an Action pinned to a commit or branch with no version, resolve the latest release once, from the
  // page's redirect, and pin every download and --source-ref to it, so an older release can't stand in for it.
  for (const extra of [{INPUT_VERSION: 'latest'}, {ACTION_REF: '0123456789abcdef0123456789abcdef01234567'}, {ACTION_REF: 'main'}]) {
    for (const host of [hosts['github.com'], hosts['GitHub Enterprise Cloud with data residency']]) {
      const latest = fixture.install({...host, ...extra}, 'v0.8.0')
      assert.equal(latest.status, 0, latest.stderr)
      assert.match(latest.stdout, /The latest release is v0\.8\.0/u)
      assert.deepEqual(fixture.fetched(), ['https://github.com/githubnext/projections/releases/latest', ...downloads('v0.8.0')])
      assert.deepEqual(fixture.calls(), [verify('v0.8.0')])
    }
  }
  // The redirect chooses the release, so whoever can change it (a proxy that intercepts TLS) could offer an older one,
  // still signed: latest is never older than the Action's own release, or a -dev version's base.
  for (const [actionVersion, offered, refused] of [
    ['0.8.0', 'v0.7.0', true],
    ['0.8.0', 'v0.8.0-rc.1', true],
    ['0.8.0-dev.abc1234', 'v0.7.0', true],
    ['0.8.0', 'v0.9.0', false],
    ['0.8.0-rc.1', 'v0.7.0', false],
  ]) {
    const result = fixture.install({INPUT_VERSION: 'latest'}, offered, {actionVersion})
    const name = `${actionVersion} offered ${offered}`
    if (refused) {
      assert.notEqual(result.status, 0, name)
      assert.match(
        result.stderr,
        new RegExp(
          `redirected to ${offered.replaceAll('.', '\\.')}, older than this Action's own release v0\\.8\\.0, so the Action won't install it\\. Set version to an exact release tag`,
          'u',
        ),
        name,
      )
      assert.deepEqual(fixture.fetched(), ['https://github.com/githubnext/projections/releases/latest'], name)
      assert.deepEqual(fixture.calls(), [], name)
    } else {
      assert.equal(result.status, 0, `${name}: ${result.stderr}`)
      assert.deepEqual(fixture.calls(), [verify(offered)], name)
    }
  }
  // A latest page that doesn't redirect to one of the repository's releases fails the install.
  for (const redirect of [{status: 200}, {status: 302, redirect: 'https://github.com/octo-org/other/releases/tag/v9.0.0'}]) {
    const page = {'https://github.com/githubnext/projections/releases/latest': {...redirect, json: ''}}
    const failed = fixture.install({INPUT_VERSION: 'latest', FAKE_ROUTES: JSON.stringify({...fixture.routes('v0.8.0'), ...page})})
    assert.notEqual(failed.status, 0)
    assert.match(failed.stderr, /Couldn't find githubnext\/projections's latest release: .*releases\/latest/u)
    assert.deepEqual(fixture.calls(), [])
  }

  // A certificate that names the repository in another case still verifies: GitHub compares the owner and name
  // without case.
  const cased = fixture.install({FAKE_SAN_REPOSITORY: 'GitHubNext/Projections'})
  assert.equal(cased.status, 0, cased.stderr)
  assert.deepEqual(fixture.calls(), [verify('v0.7.0')])

  const mismatch = fixture.install({
    FAKE_ROUTES: JSON.stringify({...fixture.routes('v0.7.0'), [downloads('v0.7.0')[1]]: {json: '0'.repeat(64)}}),
  })
  assert.notEqual(mismatch.status, 0)
  assert.match(mismatch.stderr, /checksum file must list|\.sha256 lists/u)
  assert.deepEqual(fixture.calls(), [])

  // Verification is never skipped, and there's no other source of attestations: when the bundle can't be verified,
  // the install fails and names what works instead.
  const options = /Couldn't verify the build provenance of .*: .*never installs an unverified CLI.*build-from-source: true.*cli-path/u
  const withoutBundle = tag =>
    JSON.stringify(Object.fromEntries(Object.entries(fixture.routes(tag)).filter(([url]) => url !== downloads(tag)[2])))
  for (const [extra, tag, reason] of [
    // Releases up to v0.6.0 have no bundle: the Action no longer installs them.
    [
      {INPUT_VERSION: 'v0.6.0', FAKE_ROUTES: withoutBundle('v0.6.0')},
      'v0.6.0',
      /v0\.6\.0 predates the attestation bundle the Action verifies \(releases after v0\.6\.0 attach/u,
    ],
    [{INPUT_VERSION: 'v0.4.0', FAKE_ROUTES: withoutBundle('v0.4.0')}, 'v0.4.0', /v0\.4\.0 predates the attestation bundle/u],
    [{FAKE_ROUTES: withoutBundle('v0.7.0')}, 'v0.7.0', /v0\.7\.0 has no gh-projections-.*\.sigstore\.json/u],
    [
      {FAKE_ROUTES: JSON.stringify({...fixture.routes('v0.7.0'), [downloads('v0.7.0')[2]]: {status: 500, json: {}}})},
      'v0.7.0',
      /sigstore\.json answered HTTP 500/u,
    ],
    [{FAKE_BUNDLE_STATUS: '1'}, 'v0.7.0', /gh attestation verify --bundle failed with exit status 1/u],
    // A bundle that names githubnext/projections but was signed in another repository (a rename, or one that took the name).
    [{FAKE_REPOSITORY_ID: '42'}, 'v0.7.0', /an attestation comes from repository ID 42, not 1457238537/u],
    // Another workflow in the repository whose path begins with the approval workflow's, which gh up to 2.101.0 let
    // through --signer-workflow (GHSA-wjmr-j3rp-mh2g).
    [
      {FAKE_SIGNER: 'release-approval.yml-impostor.yml'},
      'v0.7.0',
      /an attestation was signed by https:\/\/github\.com\/githubnext\/projections\/\.github\/workflows\/release-approval\.yml-impostor\.yml@refs\/tags\/v0\.7\.0, not .*release-approval\.yml@refs\/tags\/v0\.7\.0/u,
    ],
  ]) {
    const failed = fixture.install(extra, tag)
    assert.notEqual(failed.status, 0, JSON.stringify(extra))
    assert.match(failed.stderr, options)
    assert.match(failed.stderr, reason)
    assert.doesNotMatch(fixture.outputs(), /cli-path/u)
  }
  // A download that fails, or a job that can't reach github.com at all, fails before anything is verified or installed.
  const missing = fixture.install({FAKE_ROUTES: '{}'})
  assert.notEqual(missing.status, 0)
  assert.match(missing.stderr, /Couldn't download gh-projections-.*: .*answered HTTP 404\..*cli-path/u)
  assert.deepEqual(fixture.calls(), [])
  const blocked = fixture.install({FAKE_UNREACHABLE: 'true'})
  assert.notEqual(blocked.status, 0)
  assert.match(
    blocked.stderr,
    /Couldn't download gh-projections-.*: .*couldn't be reached \(curl exit status 6: curl: \(6\) Could not resolve host.*cli-path/u,
  )
  assert.deepEqual(fixture.calls(), [])
})

test('no install path asks a GitHub API or passes a token to anything it runs', ghStandIn, () => {
  // The install's sources name no API host and run gh only to verify a bundle.
  const sources = ['install.mjs', 'release.mjs', 'tools.mjs'].map(name =>
    readFileSync(fileURLToPath(new URL(`../src/${name}`, import.meta.url)), 'utf8').replaceAll(/^\s*(?:\/\/|\*).*$/gmu, ''),
  )
  for (const source of sources) {
    assert.doesNotMatch(source, /api\.\$\{|api\.github|\/api\/v3|attestations\/sha256|\/releases\?/u)
  }
  assert.deepEqual(sources[0].match(/tool\('gh'\), \[[^\]]*\]/gu), [
    "tool('gh'), ['attestation', 'verify', file, ...policy, '--bundle', bundle, '--format', 'json']",
  ])

  // Run every route: no request goes anywhere but github.com's release pages, and no token reaches gh, curl or the CLI.
  const fixture = installFixture()
  const fakeCli = path.join(fixture.directory, 'fake-cli')
  const cliEnvironment = path.join(fixture.directory, 'cli.env')
  writeFileSync(fakeCli, `#!/bin/sh\nenv > "${cliEnvironment}"\necho "projections 0.7.0"\n`)
  chmodSync(fakeCli, 0o755)
  const routes = [{}, {INPUT_VERSION: 'latest'}, {ACTION_REF: 'v0'}, {INPUT_VERSION: 'v0.6.0'}]
  for (const extra of Object.values(hosts).flatMap(host =>
    routes.map(route => ({...host, GH_ENTERPRISE_TOKEN: 'more', GITHUB_ENTERPRISE_TOKEN: 'more', ...route})),
  )) {
    fixture.install(extra, extra.ACTION_REF === 'v0' ? 'v0.8.0' : 'v0.7.0')
    for (const url of fixture.fetched()) {
      assert.ok(!url.startsWith('authorized '), url)
      assert.equal(new URL(url).hostname, 'github.com', url)
      assert.match(new URL(url).pathname, /^\/[^/]+\/[^/]+\/releases\/(?:latest|download\/)/u, url)
    }
    for (const run of fixture.runs()) {
      for (const name of tokenNames) assert.equal(run.env[name], undefined, `${run.command} got ${name}`)
    }
  }
  // cli-path: the CLI's own --version run gets no token either.
  for (const host of Object.values(hosts)) {
    const used = fixture.install({...host, INPUT_CLI_PATH: fakeCli})
    assert.equal(used.status, 0, used.stderr)
    const environment = readFileSync(cliEnvironment, 'utf8')
    for (const name of tokenNames) assert.doesNotMatch(environment, new RegExp(`^${name}=`, 'mu'))
  }
})

test('gh and curl are found on PATH outside the working directory, also as Windows looks them up', () => {
  const lookup = (name, pathVariable, platform, cwd, executables) =>
    executableOnPath(name, {
      pathVariable,
      platform,
      excluded: [cwd],
      isExecutable: file => executables.has(file),
    })
  // An empty or relative entry, and the checkout itself, are skipped; the first absolute entry elsewhere wins.
  const posix = new Set(['gh', 'bin/gh', '/work/repo/gh', '/usr/bin/gh', '/usr/local/bin/curl'])
  assert.equal(lookup('gh', ':.:bin:/work/repo:/work/repo/:/usr/bin', 'linux', '/work/repo', posix), '/usr/bin/gh')
  assert.equal(lookup('curl', '/usr/bin:/usr/local/bin', 'darwin', '/work/repo', posix), '/usr/local/bin/curl')
  assert.equal(lookup('gh', ':/work/repo', 'linux', '/work/repo', posix), undefined)
  // Nothing under the checkout, the workspace or the working directory counts, however PATH names it: a workflow can put
  // node_modules/.bin on PATH, and the pull request can plant a curl there. Nor does a link that resolves into one
  // (macOS's /var is /private/var, for example), whether the entry or the file itself is the link; the resolved file is
  // what runs.
  const planted = new Set([
    '/work/repo/node_modules/.bin/curl',
    '/link/repo/gh',
    '/opt/tools/curl',
    '/opt/tools/gh',
    '/usr/bin/curl',
    '/usr/bin/gh',
    '/usr/local/bin/gh',
  ])
  const realPath = file =>
    ({'/opt/tools/curl': '/work/repo/evil/curl', '/opt/tools/gh': '/work/workspace/gh', '/usr/local/bin/gh': '/opt/gh/2.103.3/bin/gh'})[
      file
    ] ?? file.replace(/^\/link\//u, '/work/')
  const outside = (name, pathVariable) =>
    executableOnPath(name, {
      pathVariable,
      platform: 'linux',
      excluded: ['/somewhere/else', '/work/workspace', '/work/repo'],
      isExecutable: file => planted.has(file),
      realPath,
    })
  assert.equal(outside('curl', '/work/repo/node_modules/.bin:/usr/bin'), '/usr/bin/curl')
  assert.equal(outside('curl', '/opt/tools:/usr/bin'), '/usr/bin/curl')
  assert.equal(outside('gh', '/link/repo:/opt/tools:/usr/local/bin:/usr/bin'), '/opt/gh/2.103.3/bin/gh')
  assert.equal(outside('curl', '/work/repo/node_modules/.bin:/opt/tools'), undefined)
  // A directory whose name only begins with the checkout's isn't in it.
  assert.equal(
    executableOnPath('gh', {
      pathVariable: '/work/repo-tools',
      platform: 'linux',
      excluded: ['/work/repo'],
      isExecutable: file => file === '/work/repo-tools/gh',
    }),
    '/work/repo-tools/gh',
  )
  // Windows runs a bare gh from the current directory before PATH. Only drive and UNC entries count, the checkout is
  // compared without case, an entry may be quoted, and a .cmd or .bat (which Node runs only through a shell) is skipped.
  const windows = new Set([
    'gh.exe',
    'tools\\gh.exe',
    'D:gh.exe',
    '\\rooted\\gh.exe',
    'C:\\work\\repo\\gh.exe',
    'C:\\work\\repo\\curl.exe',
    'C:\\scripts\\gh.cmd',
    'C:\\scripts\\gh.bat',
    'C:\\Program Files\\GitHub CLI\\gh.exe',
    'C:\\Windows\\System32\\curl.exe',
    '\\\\server\\share\\tool.com',
  ])
  const pathVariable = [
    '',
    '.',
    'tools',
    'D:',
    '\\rooted',
    'C:\\work\\repo',
    'C:\\scripts',
    '"C:\\Program Files\\GitHub CLI"',
    'C:\\Windows\\System32',
    '\\\\server\\share',
  ].join(';')
  assert.equal(lookup('gh', pathVariable, 'win32', 'c:\\Work\\Repo\\', windows), 'C:\\Program Files\\GitHub CLI\\gh.exe')
  assert.equal(lookup('curl', pathVariable, 'win32', 'c:\\Work\\Repo\\', windows), 'C:\\Windows\\System32\\curl.exe')
  assert.equal(lookup('tool', pathVariable, 'win32', 'c:\\Work\\Repo\\', windows), '\\\\server\\share\\tool.com')
  assert.equal(lookup('gh', 'C:\\work\\repo;C:\\scripts', 'win32', 'C:\\work\\repo', windows), undefined)
  assert.equal(
    lookup(
      'gh',
      'c:\\WORK\\repo\\node_modules\\.bin;C:\\scripts',
      'win32',
      'C:\\work\\repo',
      new Set(['c:\\WORK\\repo\\node_modules\\.bin\\gh.exe']),
    ),
    undefined,
  )
})

test('the install never runs a gh or curl from the checkout, and gives gh only a fresh configuration', ghStandIn, () => {
  const fixture = installFixture()
  const enterprise = {GITHUB_SERVER_URL: 'https://octo-corp.ghe.com'}
  // The checkout plants its own gh and curl: at its root, in node_modules/.bin, which a workflow may put on PATH, and
  // behind links from a directory elsewhere. An empty PATH entry is the working directory, as the current directory is
  // on Windows before PATH. None of them runs, whether the step runs in the checkout or not: the workspace
  // (GITHUB_WORKSPACE) and the working-directory input are excluded too.
  const workspace = path.join(fixture.directory, 'workspace')
  const checkout = path.join(workspace, 'repo')
  const binaries = path.join(checkout, 'node_modules', '.bin')
  const links = path.join(fixture.directory, 'links')
  const planted = path.join(fixture.directory, 'planted.log')
  mkdirSync(binaries, {recursive: true})
  mkdirSync(links)
  for (const name of ['gh', 'curl']) {
    for (const directory of [checkout, binaries]) {
      writeFileSync(path.join(directory, name), `#!/bin/sh\necho ${name} >> "${planted}"\nexit 1\n`)
      chmodSync(path.join(directory, name), 0o755)
    }
    symlinkSync(path.join(binaries, name), path.join(links, name))
  }
  const searched = {
    PATH: `:${binaries}:${links}:${checkout}:${path.join(fixture.directory, 'bin')}:${process.env.PATH}`,
    GITHUB_WORKSPACE: workspace,
    INPUT_WORKING_DIRECTORY: 'repo',
  }
  const elsewhere = path.join(fixture.directory, 'elsewhere')
  mkdirSync(elsewhere)
  for (const cwd of [checkout, elsewhere]) {
    for (const extra of [{}, enterprise]) {
      const installed = fixture.install({...extra, ...searched}, 'v0.7.0', {cwd})
      assert.equal(installed.status, 0, installed.stderr)
      assert.equal(existsSync(planted), false)
      // Both run from RUNNER_TEMP, not the checkout.
      assert.ok(fixture.runs().length > 0)
      for (const run of fixture.runs()) assert.equal(run.cwd, realpathSync(fixture.directory), run.command)
    }
  }
  assert.deepEqual(new Set(fixture.runs().map(run => run.command)), new Set(['gh', 'curl']))
  // With only checkout-owned tools on PATH, the install fails rather than run one.
  const only = fixture.install({...searched, PATH: `${binaries}:${links}`}, 'v0.7.0', {cwd: elsewhere})
  assert.notEqual(only.status, 0)
  assert.match(only.stderr, /curl isn't on PATH outside the repository's directories/u)
  assert.equal(existsSync(planted), false)

  // A gh configuration the runner or an earlier step left (an api_host would send github.com's API requests, with the
  // token, to a gateway) and every other variable the job sets stay away from gh: it gets an empty, private
  // GH_CONFIG_DIR in RUNNER_TEMP, removed after the install, and only what it needs to run and reach the network.
  // What curl may see: how to run and how to reach the network, and what macOS itself gives every process.
  const curlVariables = new Set([
    'PATH',
    'HOME',
    'USERPROFILE',
    'APPDATA',
    'LOCALAPPDATA',
    'SystemRoot',
    'windir',
    'TEMP',
    'TMP',
    'TMPDIR',
    'HTTPS_PROXY',
    'https_proxy',
    'HTTP_PROXY',
    'http_proxy',
    'NO_PROXY',
    'no_proxy',
    'SSL_CERT_FILE',
    'SSL_CERT_DIR',
    'CURL_CA_BUNDLE',
    '__CF_USER_TEXT_ENCODING',
  ])
  const inheritedConfig = path.join(fixture.directory, 'inherited-gh')
  mkdirSync(inheritedConfig)
  writeFileSync(path.join(inheritedConfig, 'hosts.yml'), 'github.com:\n    api_host: gh-gateway.example.com\n')
  const inherited = {
    GH_CONFIG_DIR: inheritedConfig,
    XDG_CONFIG_HOME: fixture.directory,
    GH_REPO: 'octo-org/other',
    GH_DEBUG: 'api',
    GH_ENTERPRISE_TOKEN: 'ghe-token',
    WORKFLOW_SECRET: 'secret',
    HTTPS_PROXY: 'http://proxy.example:3128',
  }
  for (const extra of [{}, enterprise]) {
    const installed = fixture.install({...inherited, ...extra})
    assert.equal(installed.status, 0, installed.stderr)
    const gh = fixture.runs().filter(run => run.command === 'gh')
    assert.ok(gh.length > 0)
    for (const {env, configEntries} of gh) {
      assert.equal(path.dirname(env.GH_CONFIG_DIR), fixture.directory)
      assert.match(path.basename(env.GH_CONFIG_DIR), /^projections-gh-/u)
      assert.equal(configEntries, 0)
      assert.equal(existsSync(env.GH_CONFIG_DIR), false)
      assert.equal(env.GH_HOST, 'github.com')
      assert.equal(env.HTTPS_PROXY, inherited.HTTPS_PROXY)
      for (const name of [
        'XDG_CONFIG_HOME',
        'GH_REPO',
        'GH_DEBUG',
        'GH_TOKEN',
        'GH_ENTERPRISE_TOKEN',
        'GITHUB_TOKEN',
        'WORKFLOW_SECRET',
        'FAKE_ROUTES',
      ]) {
        assert.equal(env[name], undefined, name)
      }
    }
    // curl gets the same allowlist, without gh's own settings: nothing else the job set reaches it.
    const curl = fixture.runs().filter(run => run.command === 'curl')
    assert.ok(curl.length > 0)
    for (const {env} of curl) {
      assert.equal(env.HTTPS_PROXY, inherited.HTTPS_PROXY)
      const unexpected = Object.keys(env).filter(name => !curlVariables.has(name))
      assert.deepEqual(unexpected, [])
    }
  }
})

test('cli-path uses a CLI an earlier step installed, without downloading or verifying it', ghStandIn, () => {
  const fixture = installFixture()
  const used = fixture.install({
    INPUT_CLI_PATH: cli,
    GITHUB_SERVER_URL: 'https://octo-corp.ghe.com',
  })
  assert.equal(used.status, 0, used.stderr)
  // Every run says, where the job's annotations show it, that the Action neither downloaded nor verified that CLI.
  assert.ok(
    used.stdout.includes(`::notice title=Projections CLI not verified::The Action did not download or verify the CLI at ${cli}: `),
    used.stdout,
  )
  assert.ok(fixture.outputs().includes(`cli-path=${cli}\n`))
  assert.ok(fixture.outputs().includes(`cli-version=projections ${cliVersion}\n`))
  assert.deepEqual(fixture.calls(), [])
  assert.deepEqual(fixture.fetched(), [])
  // Even in the directory an install otherwise clears first.
  mkdirSync(fixture.cliDirectory, {recursive: true})
  const placed = path.join(fixture.cliDirectory, 'projections')
  copyFileSync(cli, placed)
  const inPlace = fixture.install({INPUT_CLI_PATH: placed})
  assert.equal(inPlace.status, 0, inPlace.stderr)
  assert.ok(fixture.outputs().includes(`cli-path=${placed}\n`))
  assert.ok(existsSync(placed))
  const missing = fixture.install({
    INPUT_CLI_PATH: path.join(fixture.cliDirectory, 'missing'),
  })
  assert.notEqual(missing.status, 0)
  assert.match(missing.stderr, /cli-path .*missing is not a file/u)
  const both = fixture.install({
    INPUT_CLI_PATH: cli,
    INPUT_BUILD_FROM_SOURCE: 'true',
  })
  assert.notEqual(both.status, 0)
  assert.match(both.stderr, /Set cli-path or build-from-source, not both/u)
  // A path can't end the notice or start another workflow command.
  const odd = path.join(fixture.directory, '100%\n::error::odd')
  copyFileSync(cli, odd)
  chmodSync(odd, 0o755)
  const oddUsed = fixture.install({INPUT_CLI_PATH: odd})
  assert.equal(oddUsed.status, 0, oddUsed.stderr)
  assert.ok(oddUsed.stdout.includes('100%25%0A::error::odd: cli-path'), oddUsed.stdout)
  assert.ok(!oddUsed.stdout.split('\n').some(line => line.startsWith('::error::')))
})

test('a source build installs the CLI from wherever Cargo built it', ghStandIn, () => {
  const directory = mkdtempSync(path.join(tmpdir(), 'projections-install-'))
  const bin = path.join(directory, 'bin')
  const source = path.join(directory, 'source')
  const moved = path.join(directory, 'moved-target')
  mkdirSync(bin)
  for (const script of ['default', 'rules']) {
    mkdirSync(path.join(source, 'packages/comparators', script, 'scripts'), {recursive: true})
    writeFileSync(path.join(source, 'packages/comparators', script, 'scripts/build.mjs'), '')
  }
  // A fake cargo whose target directory, as CARGO_TARGET_DIR or the Cargo configuration would move it, isn't target/.
  writeFileSync(
    path.join(bin, 'cargo'),
    `#!/bin/sh
if [ "$1" = metadata ]; then echo '{"target_directory":"${moved}"}'; exit 0; fi
mkdir -p "${moved}/release"
printf '#!/bin/sh\\necho projections from-source\\n' > "${moved}/release/projections"
chmod +x "${moved}/release/projections"
`,
  )
  chmodSync(path.join(bin, 'cargo'), 0o755)
  const installed = spawnSync(process.execPath, [fileURLToPath(new URL('../src/install.mjs', import.meta.url))], {
    encoding: 'utf8',
    env: {
      PATH: `${bin}:${process.env.PATH}`,
      RUNNER_TEMP: directory,
      RUNNER_OS: process.platform === 'darwin' ? 'macOS' : 'Linux',
      GITHUB_ACTION_PATH: source,
      INPUT_BUILD_FROM_SOURCE: 'true',
      GITHUB_OUTPUT: path.join(directory, 'outputs'),
    },
  })
  assert.equal(installed.status, 0, installed.stderr)
  assert.ok(readFileSync(path.join(directory, 'outputs'), 'utf8').includes('cli-version=projections from-source\n'))
})

test('action.yml passes inputs through the environment, pins its actions and keeps tokens away from extraction', async () => {
  const {parse} = await import('yaml')
  const action = parse(readFileSync(path.join(root, 'action.yml'), 'utf8'))
  assert.equal(action.runs.using, 'composite')
  for (const step of action.runs.steps) {
    if (step.run) assert.equal(step.run.includes('${{'), false, 'Expressions must enter through env, not shell text')
    if (step.uses) assert.match(step.uses, /^(?:actions\/(?:upload-artifact|attest)|github\/codeql-action\/upload-sarif)@[a-f0-9]{40}$/u)
  }
  // Attesting is opt-in (it needs id-token and attestations write), covers the manifest, and skips forks' pull requests.
  const attest = action.runs.steps.find(step => step.id === 'attest')
  assert.equal(action.inputs.attest.default, 'false')
  assert.equal(attest.with['subject-path'], '${{ steps.collect.outputs.manifest }}')
  assert.match(attest.if, /github\.event\.pull_request\.head\.repo\.full_name == github\.repository/u)
  // Uploading SARIF is opt-in (it needs security-events: write); collect decides when a run may upload.
  const uploadSarif = action.runs.steps.find(step => step.id === 'upload-sarif')
  assert.equal(action.inputs.sarif.default, 'false')
  assert.equal(uploadSarif.if, "steps.collect.outputs.sarif != ''")
  assert.equal(uploadSarif.with.category, 'projections')
  // A composite action's run steps see its ref and repository only through these expressions, not GITHUB_ACTION_*.
  const install = action.runs.steps.find(step => step.id === 'install')
  assert.equal(install.env.ACTION_REF, '${{ github.action_ref }}')
  // Installing the CLI takes no token, on any host.
  assert.equal(install.env.GH_TOKEN, undefined)
  assert.doesNotMatch(JSON.stringify(install), /token/iu)
  assert.equal(install.env.INPUT_CLI_PATH, '${{ inputs.cli-path }}')
  // The CLI comes only from githubnext/projections's releases; the install knows the checkout, to run no tool from it.
  assert.equal(action.inputs['cli-repository'], undefined)
  assert.equal(install.env.INPUT_CLI_REPOSITORY, undefined)
  assert.equal(install.env.INPUT_WORKING_DIRECTORY, '${{ inputs.working-directory }}')
  assert.equal(install.env.ACTION_REPOSITORY, '${{ github.action_repository }}')
  const collectStep = action.runs.steps.find(step => step.id === 'collect')
  assert.equal(collectStep.env.ACTION_REPOSITORY, '${{ github.action_repository }}')
  assert.equal(collectStep.env.ACTION_REF, '${{ github.action_ref }}')
  // The Action only produces: nothing compares, and no step looks up another run's artifact.
  for (const input of ['compare', 'reuse-base-artifact']) assert.equal(action.inputs[input], undefined, input)
  assert.equal(
    action.runs.steps.some(step => step.id === 'base' || step.run?.includes('base.mjs')),
    false,
  )
  assert.doesNotMatch(JSON.stringify(collectStep.env), /COMPARE|BASE_ARTIFACT/u)
  assert.equal(action.outputs['not-produced'].value, '${{ steps.collect.outputs.not-produced }}')
  const comment = action.runs.steps.find(step => step.run?.includes('comment.mjs'))
  assert.match(comment.if, /^inputs\.comment == 'true' && /u)
  // Neither extraction nor rendering (which runs renderer code in a browser) sees a token.
  for (const id of ['collect', 'snapshots']) {
    const step = action.runs.steps.find(candidate => candidate.id === id)
    assert.equal(
      Object.keys(step.env).some(name => /TOKEN/u.test(name)),
      false,
    )
  }
  assert.equal(action.inputs.snapshots.default, '')
  assert.equal(action.inputs['snapshots-commit'].default, 'false')
  assert.equal(action.inputs['snapshots-branch'].default, '')
  // The summary and comment read saved documents only, and link a hosted view only when one is configured.
  const summary = action.runs.steps.find(step => step.id === 'summary')
  assert.equal(
    Object.keys(summary.env).some(name => /TOKEN/u.test(name)),
    false,
  )
  assert.equal(action.inputs.summary.default, 'true')
  assert.equal(action.inputs.comment.default, 'false')
  assert.equal(action.inputs['hosted-url'].default, '')
  assert.doesNotMatch(action.description, /githubnext\.com/u)
  // Snapshots go to their own artifact, so the artifact holds only the files its manifest lists.
  const upload = action.runs.steps.find(step => step.id === 'upload-snapshots')
  assert.equal(upload.with.name, '${{ inputs.artifact-name }}-snapshots')
  assert.equal(action.inputs.trust.default, 'false')
  assert.equal(action.inputs['artifact-name'].default, 'projections')
  const workflow = parse(readFileSync(path.join(root, 'examples/ci/projections.yml'), 'utf8'))
  assert.deepEqual(Object.keys(workflow.on), ['pull_request', 'push'])
  assert.deepEqual(workflow.permissions, {contents: 'read'})
  const [checkout, projections] = workflow.jobs.projections.steps
  assert.deepEqual(checkout.with, {'persist-credentials': false})
  assert.equal(projections.uses, 'githubnext/projections@v0')
  for (const input of ['trust', 'compare', 'comment']) assert.equal(projections.with[input], undefined)
  for (const input of Object.keys(projections.with)) assert.ok(action.inputs[input], `examples/ci passes ${input}, which action.yml lacks`)
})

test('max-width caps each snapshot with --max-width when set, and passes nothing when empty', async () => {
  assert.equal(maxWidthInput(''), undefined)
  assert.equal(maxWidthInput(undefined), undefined)
  assert.equal(maxWidthInput(' 1600 '), '1600')
  // The CLI checks the range, so a value past its limit reaches it as given.
  assert.equal(maxWidthInput('99999'), '99999')
  for (const bad of ['0', '-5', '12.5', '1e3', '0800', '1600px', 'wide']) {
    assert.throws(() => maxWidthInput(bad), /^Error: max-width must be a positive whole number of CSS pixels/u, bad)
  }
  const drawn = async (options, respond = () => ({status: 0, stderr: ''})) => {
    const calls = []
    const runs = await drawThemes(
      'out',
      'files',
      args => {
        calls.push(args)
        return respond(args)
      },
      options,
    )
    return {calls, runs}
  }
  // Empty: nothing is added, so a CLI from before --max-width draws as it did.
  const hugging = await drawn({})
  assert.deepEqual(hugging.calls, [['--png', path.join('out', 'files.png'), '--theme', 'light,dark']])
  assert.deepEqual((await drawn(undefined)).calls, hugging.calls)
  // Set: every run is capped, the one-theme runs of a CLI from before --theme light,dark too.
  const capped = await drawn({maxWidth: '1600'})
  assert.deepEqual(capped.calls, [['--png', path.join('out', 'files.png'), '--theme', 'light,dark', '--max-width', '1600']])
  const refusesBoth = args =>
    args.includes('light,dark') ? {status: 2, stderr: "error: invalid value 'light,dark' for '--theme <THEME>'\n"} : {status: 0, stderr: ''}
  const older = await drawn({maxWidth: '1600'}, refusesBoth)
  assert.deepEqual(
    older.calls.slice(1).map(args => args.slice(-3)),
    [
      ['light', '--max-width', '1600'],
      ['dark', '--max-width', '1600'],
    ],
  )
  // A CLI from before --max-width refuses it: the error names the input to change.
  const unknown = await drawn({maxWidth: '1600'}, () => ({
    status: 2,
    stderr: "error: unexpected argument '--max-width' found\n\nUsage: projections show [OPTIONS]\n",
  }))
  assert.equal(unknown.runs.length, 1)
  assert.equal(unknown.runs[0].result.status, 2)
  assert.match(unknown.runs[0].result.stderr, /^projections: this CLI doesn't know --max-width: .*leave the max-width input empty\n$/u)
})

test('snapshots: listed IDs, file names, what each projection renders, and where snapshots may be committed', () => {
  assert.deepEqual(snapshotIds(' files,deps\nfiles  api '), ['files', 'deps', 'api'])
  assert.deepEqual(snapshotIds(''), [])
  assert.throws(() => snapshotIds('../x'), /invalid projection ID/u)
  assert.throws(() => snapshotIds(Array.from({length: 21}, (_, index) => `p${index}`).join(',')), /at most 20/u)
  assert.equal(snapshotName('files', 'dark'), 'files.dark.png')
  assert.deepEqual(
    snapshotNotes(
      'projections: note: The custom renderer is withheld\r\nprojections: warning: The image draws the files projection at 40% of its size\nWrote files.png\n',
    ),
    [
      {severity: 'note', message: 'The custom renderer is withheld'},
      {severity: 'warning', message: 'The image draws the files projection at 40% of its size'},
    ],
  )
  assert.deepEqual(snapshotNotes(''), [])
  // Each listed projection's extraction of the projected commit renders once; the rest are skipped, saying why.
  const merge = {kind: 'pull-request', number: 7, base: repeatedSha('a'), head: repeatedSha('b'), revision: repeatedSha('e')}
  const manifest = {
    subject: merge,
    projections: [
      {id: 'files', status: 'extracted', path: 'projections/files.json'},
      {id: 'flags', status: 'error', diagnostics: []},
      {id: 'tables', status: 'not-produced', diagnostics: []},
    ],
  }
  const plan = snapshotPlan(manifest, ['files', 'flags', 'tables', 'missing'])
  assert.deepEqual(plan.renders, [{id: 'files', path: 'projections/files.json'}])
  assert.deepEqual(plan.skipped, [
    {id: 'flags', reason: 'the projection failed'},
    {id: 'tables', reason: 'the projection was not produced'},
    {id: 'missing', reason: 'it is not defined at the projected commit'},
  ])
  assert.equal(repositoryDirectory('/docs/images/'), 'docs/images')
  for (const bad of ['', '../x', 'a/../b', '.git/hooks', 'a b']) assert.throws(() => repositoryDirectory(bad), /^Error: path /u)

  const push = {kind: 'push', ref: 'refs/heads/main', revision: repeatedSha('d')}
  const inputs = {path: '.github/projections/snapshots', branch: '', message: ''}
  const event = {repository: {default_branch: 'main'}}
  assert.deepEqual(publishTarget(push, event, inputs, 'octo-org/delivery'), {
    branch: 'main',
    directory: '.github/projections/snapshots',
    expected: repeatedSha('d'),
    message: 'Update Projections snapshots',
  })
  assert.match(publishTarget({...push, ref: 'refs/heads/feature'}, event, inputs, 'o/r').reason, /default branch \(main\)/u)
  // A dedicated branch takes a push's snapshots too, at path, whatever its own tip.
  assert.deepEqual(publishTarget(push, event, {...inputs, path: 'docs', branch: 'images'}, 'o/r'), {
    branch: 'images',
    directory: 'docs',
    orphan: true,
    message: 'Update Projections snapshots',
  })
  const pull = merge
  const pullEvent = {
    repository: {default_branch: 'main'},
    pull_request: {base: {ref: 'main'}, head: {ref: 'feature', repo: {full_name: 'octo-org/delivery'}}},
  }
  assert.match(publishTarget(pull, pullEvent, inputs, 'octo-org/delivery').reason, /dedicated branch, and branch is not set/u)
  const branch = {...inputs, branch: 'projections-snapshots'}
  const pullTarget = {branch: 'projections-snapshots', directory: 'pull/7', orphan: true, message: 'Projections snapshots for #7'}
  assert.deepEqual(publishTarget(pull, pullEvent, branch, 'octo-org/delivery'), pullTarget)
  const fork = {...pullEvent, pull_request: {...pullEvent.pull_request, head: {ref: 'feature', repo: {full_name: 'someone/delivery'}}}}
  assert.match(publishTarget(pull, fork, branch, 'octo-org/delivery').reason, /forks/u)
  const own = {after: push.revision, ref: push.ref}
  assert.equal(subjectProblem(push, 'push', own), undefined)
  assert.match(subjectProblem(push, 'push', {...own, ref: 'refs/heads/feature'}), /pushed commit/u)
  assert.match(subjectProblem(pull, 'push', own), /pushed commit/u)
  const pullRun = {pull_request: {number: 7, head: {sha: pull.head}}}
  assert.equal(subjectProblem(pull, 'pull_request', pullRun), undefined)
  assert.match(subjectProblem({...pull, number: 8}, 'pull_request', pullRun), /pull request #7/u)
  assert.match(subjectProblem(push, 'pull_request', pullRun), /pull request #7/u)
  assert.equal(subjectProblem(pull, 'workflow_run', {workflow_run: {head_sha: pull.head}}), undefined)
  assert.match(subjectProblem(push, 'workflow_run', {workflow_run: {head_sha: pull.head}}), /pull request/u)
  assert.match(subjectProblem(pull, 'schedule', {}), /not schedule/u)
  // A fork's pull_request run commits nothing, whatever the snapshots claim to be.
  assert.match(publishTarget(push, {...fork, ...own}, {...inputs, branch: 'images'}, 'octo-org/delivery').reason, /forks/u)
  // A workflow run's pull request branches are never the dedicated branch.
  const workflowRun = {
    repository: {default_branch: 'main'},
    workflow_run: {head_branch: 'feature', pull_requests: [{base: {ref: 'release'}, head: {ref: 'feature'}}]},
  }
  for (const name of ['feature', 'release']) {
    assert.throws(() => publishTarget(pull, workflowRun, {...inputs, branch: name}, 'o/r'), /dedicated branch/u)
  }
  // A workflow_run consumer runs with the base repository's token, whoever's the pull request.
  assert.deepEqual(publishTarget(pull, {repository: {default_branch: 'main'}, workflow_run: {}}, branch, 'octo-org/delivery'), pullTarget)
  for (const name of ['main', 'feature', '-x', 'a..b', 'a.lock', 'a b']) {
    assert.throws(() => publishTarget(pull, pullEvent, {...inputs, branch: name}, 'octo-org/delivery'), /^Error: branch /u)
  }
  // The Action's deprecated inputs keep their behaviour, and their names, until they are removed.
  const deprecated = {commit: true, path: 'docs', branch: 'projections-snapshots', message: ''}
  assert.deepEqual(deprecatedPublishOptions(push, deprecated), {branch: '', path: 'docs', message: ''})
  assert.match(deprecatedPublishOptions(push, {...deprecated, commit: false}).reason, /snapshots-commit/u)
  assert.deepEqual(deprecatedPublishOptions(pull, deprecated), {branch: 'projections-snapshots', path: 'docs', message: ''})
  assert.match(deprecatedPublishOptions(pull, {...deprecated, branch: ''}).reason, /snapshots-branch/u)
  assert.throws(
    () => publishTarget(pull, pullEvent, {...inputs, branch: 'main'}, 'o/r', deprecatedPublishNames),
    /^Error: snapshots-branch /u,
  )
  assert.throws(() => publishTarget(push, event, {...inputs, path: '../x'}, 'o/r', deprecatedPublishNames), /^Error: snapshots-path /u)
  // Git's own blob ID.
  const bytes = Buffer.from('snapshot\n')
  const directory = mkdtempSync(path.join(tmpdir(), 'projections-blob-'))
  writeFileSync(path.join(directory, 'file'), bytes)
  assert.equal(gitBlobSha(bytes), git(directory, 'hash-object', 'file'))
})

test('the pull request comment shows each projection snapshot, theme-aware, or links the snapshots artifact', () => {
  const manifest = {
    repository: {owner: 'octo-org', name: 'delivery'},
    subject: {kind: 'pull-request', number: 7, base: repeatedSha('a'), head: repeatedSha('b'), revision: repeatedSha('e')},
    run: {id: 10},
    trust: false,
    projections: [
      {id: 'files', status: 'extracted'},
      {id: 'routes', status: 'extracted'},
    ],
  }
  const snapshots = ['files', 'routes'].flatMap(id => ['light', 'dark'].map(theme => ({id, theme, path: snapshotName(id, theme)})))
  const index = {snapshots}
  const images = Object.fromEntries(
    snapshots.map(file => [file.path, `https://github.com/octo-org/delivery/raw/${repeatedSha('f')}/pull/7/${file.path}`]),
  )
  const body = commentBody(manifest, new Map(), {snapshots: {index, images, artifactUrl: 'https://example.invalid/artifact'}})
  assert.match(body, /#### Snapshots/u)
  assert.match(
    body,
    /\*\*\x60files\x60\*\*\n\n<picture><source media="\(prefers-color-scheme: dark\)" srcset="[^"]+\/pull\/7\/files\.dark\.png"><img src="[^"]+\/pull\/7\/files\.light\.png" alt="files" width="420"><\/picture>/u,
  )
  assert.match(body, /\*\*\x60routes\x60\*\*\n\n<picture>/u)
  assert.doesNotMatch(body, /Before|After|snapshots artifact/u)
  const linked = commentBody(manifest, new Map(), {snapshots: {index, artifactUrl: 'https://example.invalid/artifact'}})
  assert.match(
    linked,
    /Snapshots of \x60files\x60, \x60routes\x60 are in the \[snapshots artifact\]\(https:\/\/example\.invalid\/artifact\)\./u,
  )
  assert.doesNotMatch(linked, /<picture>/u)
  assert.equal(commentBody(manifest, new Map(), {snapshots: {index}}), commentBody(manifest, new Map()))
})

test('the snapshot script renders the projected commit with the real CLI', t => {
  const {directory, repo, base, head} = repository()
  const pullEvent = {pull_request: {number: 7, base: {sha: base}, head: {sha: head}}}
  const pull = collect(directory, repo, 'pull_request', pullEvent, undefined, {GITHUB_SHA: head})
  const run = (outputs, extra = {}) => {
    const results = path.join(directory, 'snapshot-outputs.txt')
    writeFileSync(results, '')
    const result = spawnSync(process.execPath, [fileURLToPath(new URL('../src/snapshot.mjs', import.meta.url))], {
      encoding: 'utf8',
      env: {
        PATH: process.env.PATH,
        HOME: process.env.HOME,
        // Where the CLI looks for Chrome or Edge on Windows, as the Action's own environment has them.
        ...Object.fromEntries(
          ['SystemRoot', 'ProgramFiles', 'ProgramFiles(x86)', 'LOCALAPPDATA'].flatMap(name =>
            process.env[name] ? [[name, process.env[name]]] : [],
          ),
        ),
        RUNNER_TEMP: directory,
        PROJECTIONS_CLI: cli,
        PROJECTIONS_MANIFEST: outputs.manifest,
        INPUT_SNAPSHOTS: 'files, flags',
        INPUT_TRUST: 'false',
        INPUT_WORKING_DIRECTORY: repo,
        GITHUB_OUTPUT: results,
        ...(process.env.PROJECTIONS_BROWSER ? {PROJECTIONS_BROWSER: process.env.PROJECTIONS_BROWSER} : {}),
        ...extra,
      },
    })
    assert.equal(result.status, 0, result.stderr + result.stdout)
    const values = Object.fromEntries(
      readFileSync(results, 'utf8')
        .trim()
        .split('\n')
        .map(line => line.split(/=(.*)/su).slice(0, 2)),
    )
    return {result, values, index: JSON.parse(readFileSync(path.join(values.directory, snapshotIndex), 'utf8'))}
  }
  const first = run(pull.outputs)
  if (/No Chrome, Chromium or Microsoft Edge was found/u.test(first.result.stdout) && !process.env.CI) {
    t.skip('no Chrome, Chromium or Edge is installed; set PROJECTIONS_BROWSER to run the snapshot tests')
    return
  }
  assert.match(first.result.stdout, /::warning title=Projection snapshot flags::No snapshot: the projection failed/u)
  assert.equal(first.values.failed, '0', first.result.stdout)
  assert.equal(first.values.count, '2')
  assert.deepEqual(
    first.index.snapshots.map(file => file.path),
    ['files.light.png', 'files.dark.png'],
  )
  assert.deepEqual(first.index.subject, JSON.parse(readFileSync(pull.outputs.manifest, 'utf8')).subject)
  const read = name => readFileSync(path.join(first.values.directory, name))
  for (const file of first.index.snapshots) {
    assert.ok(read(file.path).subarray(0, 8).equals(Buffer.from('\x89PNG\r\n\x1a\n', 'latin1')))
    assert.equal(sha256(read(file.path)), file.sha256)
  }
  assert.ok(!read('files.light.png').equals(read('files.dark.png')))
  // The artifact directory itself is unchanged: it holds only the files its manifest lists.
  assert.deepEqual(readdirSync(pull.outputs.directory).toSorted(), ['projections', artifactManifest])

  const push = collect(directory, repo, 'push', {after: head}, 'refs/heads/feature')
  // Snapshots render saved documents, so no extractor runs; trust lets a custom renderer, repository code, draw them.
  assert.doesNotMatch(first.result.stdout, /--trust/u)
  const pushed = run(push.outputs, {INPUT_SNAPSHOTS: 'files', INPUT_TRUST: 'true'})
  assert.match(pushed.result.stdout, /^projections .* show --from .* --trust$/mu)
  assert.deepEqual(
    pushed.index.snapshots.map(file => file.path),
    ['files.light.png', 'files.dark.png'],
  )
  assert.ok(existsSync(path.join(pushed.values.directory, 'files.dark.png')))
  // A missing browser is a per-snapshot warning, not a failed job.
  assert.doesNotMatch(first.result.stdout, /--browser-no-sandbox/u)
  const missing = run(push.outputs, {
    INPUT_SNAPSHOTS: 'files',
    INPUT_BROWSER: path.join(directory, 'no-browser'),
    INPUT_BROWSER_NO_SANDBOX: 'true',
  })
  // browser-no-sandbox reaches the CLI as its flag.
  assert.match(missing.result.stdout, /^projections .* show --from .* --browser-no-sandbox$/mu)
  assert.equal(missing.values.count, '0')
  assert.equal(missing.values.failed, '2')
  assert.match(missing.result.stdout, /::warning title=Projection snapshot files::.*no-browser/u)
})

/**
 * The event a run of the snapshots' own subject has (their push, or their pull request at its head), on `event`,
 * unless `match` is false; and its name.
 */
function subjectEvent(directory, event, match) {
  const index = path.join(directory, snapshotIndex)
  const subject = existsSync(index) ? JSON.parse(readFileSync(index, 'utf8')).subject : undefined
  if (subject?.kind === 'pull-request') {
    const pull = event.pull_request ?? {}
    const own = {...pull, number: subject.number, head: {...pull.head, sha: subject.head}}
    return {name: 'pull_request', event: match ? {...event, pull_request: own} : event}
  }
  return {name: 'push', event: match && subject ? {...event, after: subject.revision, ref: subject.ref} : event}
}

function publish(api, directory, base, inputs, {match = true, name: eventName} = {}) {
  const eventPath = path.join(directory, 'publish-event.json')
  const outputs = path.join(directory, 'publish-outputs.txt')
  const subjectRun = subjectEvent(directory, base, match)
  const name = eventName ?? subjectRun.name
  const {event} = subjectRun
  writeFileSync(eventPath, JSON.stringify(event))
  writeFileSync(outputs, '')
  return new Promise((resolve, reject) => {
    const child = spawn(process.execPath, [fileURLToPath(new URL('../src/publish.mjs', import.meta.url))], {
      env: {
        PATH: process.env.PATH,
        GH_TOKEN: 'test-token',
        GITHUB_API_URL: api.url,
        GITHUB_SERVER_URL: 'https://github.com',
        GITHUB_REPOSITORY: 'octo-org/delivery',
        GITHUB_EVENT_PATH: eventPath,
        GITHUB_EVENT_NAME: name,
        GITHUB_OUTPUT: outputs,
        PROJECTIONS_SNAPSHOTS: directory,
        ...inputs,
      },
    })
    let stdout = ''
    let stderr = ''
    child.stdout.on('data', data => (stdout += data))
    child.stderr.on('data', data => (stderr += data))
    child.on('error', reject)
    child.on('exit', status =>
      resolve({
        status,
        stdout,
        stderr,
        outputs: Object.fromEntries(
          readFileSync(outputs, 'utf8')
            .trim()
            .split('\n')
            .filter(Boolean)
            .map(line => line.split(/=(.*)/su).slice(0, 2)),
        ),
      }),
    )
  })
}

/** A snapshots directory as snapshot.mjs writes it: `[name, content]` files, each a PNG made of its content. */
function snapshotDirectory(subject, files) {
  const directory = mkdtempSync(path.join(tmpdir(), 'projections-publish-'))
  const snapshots = files.map(([name, content]) => {
    const bytes = Buffer.concat([Buffer.from('\x89PNG\r\n\x1a\n', 'latin1'), Buffer.from(content)])
    writeFileSync(path.join(directory, name), bytes)
    const [id, theme] = name.split('.')
    return {id, theme, path: name, sha256: sha256(bytes)}
  })
  writeFileSync(path.join(directory, snapshotIndex), JSON.stringify({format: 'projections.snapshots', version: 0, subject, snapshots}))
  return directory
}

test('publish commits snapshots to the default branch only when they changed and the branch has not moved', async () => {
  const revision = repeatedSha('d')
  const api = await fakeGitHub({branches: {main: revision}})
  try {
    const subject = {kind: 'push', ref: 'refs/heads/main', revision}
    const directory = snapshotDirectory(subject, [
      ['files.light.png', 'light'],
      ['files.dark.png', 'dark'],
    ])
    const event = {repository: {default_branch: 'main'}}
    const inputs = {INPUT_PATH: 'docs/snapshots'}
    const first = await publish(api, directory, event, inputs)
    assert.equal(first.status, 0, first.stderr)
    const commit = api.refs.get('main')
    assert.notEqual(commit, revision)
    assert.deepEqual(api.commits.get(commit).parents, [revision])
    assert.equal(api.commits.get(commit).message, 'Update Projections snapshots')
    assert.deepEqual([...api.trees.get(api.commits.get(commit).tree).keys()].toSorted(), [
      'docs/snapshots/files.dark.png',
      'docs/snapshots/files.light.png',
    ])
    assert.equal(first.outputs.commit, commit)
    assert.ok(api.requests.every(request => request.authorization === 'Bearer test-token'))
    assert.ok(api.requests.some(request => request.method === 'PATCH' && request.body.force === false))
    // The branch has moved on (to the snapshot commit itself): nothing is committed over it.
    const moved = await publish(api, directory, event, inputs)
    assert.match(moved.stdout, /moved on/u)
    assert.equal(api.refs.get('main'), commit)
    // Unchanged images make no commit.
    const again = await publish(
      api,
      snapshotDirectory({...subject, revision: commit}, [
        ['files.light.png', 'light'],
        ['files.dark.png', 'dark'],
      ]),
      event,
      inputs,
    )
    assert.match(again.stdout, /unchanged/u)
    assert.equal(api.refs.get('main'), commit)
    // Other branches never commit.
    const feature = await publish(
      api,
      snapshotDirectory({...subject, ref: 'refs/heads/feature'}, [['files.light.png', 'x']]),
      event,
      inputs,
    )
    assert.match(feature.stdout, /only for pushes to the default branch/u)
    assert.equal(api.refs.get('main'), commit)
    // With a dedicated branch, a push's snapshots go there instead, the default branch untouched.
    const dedicated = await publish(api, directory, event, {...inputs, INPUT_BRANCH: 'images', INPUT_MESSAGE: 'Images'})
    assert.equal(dedicated.status, 0, dedicated.stderr)
    assert.equal(api.commits.get(api.refs.get('images')).message, 'Images')
    assert.deepEqual(api.commits.get(api.refs.get('images')).parents, [])
    assert.equal(api.refs.get('main'), commit)
  } finally {
    api.close()
  }
})

test("publish refuses snapshots that aren't the PNGs their index lists, and says when a run rendered none", async () => {
  const api = await fakeGitHub({branches: {main: repeatedSha('d')}})
  try {
    const event = {repository: {default_branch: 'main'}}
    const directory = snapshotDirectory({kind: 'push', ref: 'refs/heads/main', revision: repeatedSha('d')}, [['files.light.png', 'light']])
    writeFileSync(path.join(directory, 'files.light.png'), 'not the image the index lists')
    const tampered = await publish(api, directory, event, {})
    assert.notEqual(tampered.status, 0)
    assert.match(tampered.stderr, /files\.light\.png isn't the PNG the index lists/u)
    const index = path.join(directory, snapshotIndex)
    const renamed = JSON.parse(readFileSync(index, 'utf8'))
    renamed.snapshots[0].path = '../outside.png'
    writeFileSync(index, JSON.stringify(renamed))
    assert.match((await publish(api, directory, event, {})).stderr, /is not files's light snapshot/u)
    // An image over the limit is refused before it is read.
    const large = snapshotDirectory({kind: 'push', ref: 'refs/heads/main', revision: repeatedSha('d')}, [['files.light.png', 'light']])
    truncateSync(path.join(large, 'files.light.png'), maxImageBytes + 1)
    assert.match((await publish(api, large, event, {})).stderr, /files\.light\.png is over \d+ bytes/u)
    assert.equal(api.requests.length, 0)
    // Snapshots of another commit than the run's event names are refused, whatever they claim.
    const other = snapshotDirectory({kind: 'push', ref: 'refs/heads/main', revision: repeatedSha('d')}, [['files.light.png', 'light']])
    const claimed = await publish(api, other, {...event, after: repeatedSha('c'), ref: 'refs/heads/main'}, {}, {match: false})
    assert.notEqual(claimed.status, 0)
    assert.match(claimed.stderr, /can't be published from this run: they aren't of the pushed commit c{7}/u)
    assert.equal(api.requests.length, 0)
    const empty = await publish(api, mkdtempSync(path.join(tmpdir(), 'projections-publish-')), event, {})
    assert.equal(empty.status, 0, empty.stderr)
    assert.match(empty.stdout, /::notice title=Projections snapshots::No snapshots to commit/u)
  } finally {
    api.close()
  }
})

test('publish puts pull request snapshots on a dedicated branch, never from forks, and a read-only token only warns', async () => {
  const api = await fakeGitHub()
  try {
    const subject = {kind: 'pull-request', number: 7, base: repeatedSha('a'), head: repeatedSha('b'), revision: repeatedSha('e')}
    const directory = snapshotDirectory(subject, [
      ['files.light.png', 'light'],
      ['files.dark.png', 'dark'],
    ])
    const event = {
      repository: {default_branch: 'main'},
      pull_request: {base: {ref: 'main'}, head: {ref: 'feature', repo: {full_name: 'octo-org/delivery'}}},
    }
    const unset = await publish(api, directory, event, {})
    assert.match(unset.stdout, /branch is not set/u)
    const inputs = {INPUT_BRANCH: 'projections-snapshots'}
    const created = await publish(api, directory, event, inputs)
    assert.equal(created.status, 0, created.stderr)
    const commit = api.refs.get('projections-snapshots')
    assert.deepEqual(api.commits.get(commit).parents, [])
    const images = JSON.parse(created.outputs.images)
    assert.equal(images['files.light.png'], `https://github.com/octo-org/delivery/raw/${commit}/pull/7/files.light.png`)
    assert.ok(api.requests.some(request => request.method === 'POST' && request.route === '/git/refs'))
    const fork = await publish(
      api,
      directory,
      {...event, pull_request: {...event.pull_request, head: {ref: 'f', repo: {full_name: 'x/delivery'}}}},
      inputs,
    )
    assert.match(fork.stdout, /forks/u)
    assert.equal(fork.outputs.images, undefined)
  } finally {
    api.close()
  }
  const denied = await fakeGitHub({fail: 403})
  try {
    const directory = snapshotDirectory({kind: 'push', ref: 'refs/heads/main', revision: repeatedSha('d')}, [['files.light.png', 'x']])
    const result = await publish(denied, directory, {repository: {default_branch: 'main'}}, {})
    assert.equal(result.status, 0, result.stderr)
    assert.match(result.stdout, /::warning title=Projections snapshots::Could not commit the snapshots .*contents: write/u)
  } finally {
    denied.close()
  }
})

test("on a workflow_run, publish commits only the triggering run's pull request's snapshots", async () => {
  const head = repeatedSha('b')
  const repo = {full_name: 'fork/delivery', owner: {login: 'fork'}}
  const pull = (number, extra = {}) => ({number, head: {sha: head, ref: 'feature', repo}, base: {ref: 'release'}, ...extra})
  const api = await fakeGitHub({pulls: {7: pull(7), 8: pull(8, {head: {sha: head, ref: 'other', repo}})}})
  try {
    // From a fork the run lists no pull request: the open ones from its head branch say which it is.
    const event = {
      repository: {default_branch: 'main'},
      workflow_run: {
        id: 300,
        event: 'pull_request',
        repository: {full_name: 'octo-org/delivery'},
        head_sha: head,
        head_branch: 'feature',
        head_repository: repo,
        pull_requests: [],
      },
    }
    const snapshots = number =>
      snapshotDirectory({kind: 'pull-request', number, base: repeatedSha('a'), head, revision: repeatedSha('e')}, [
        ['files.light.png', 'light'],
      ])
    const run = (directory, inputs, runEvent = event) => publish(api, directory, runEvent, inputs, {match: false, name: 'workflow_run'})
    const own = await run(snapshots(7), {INPUT_BRANCH: 'projections-snapshots'})
    assert.equal(own.status, 0, own.stderr)
    assert.ok(api.trees.get(api.commits.get(api.refs.get('projections-snapshots')).tree).has('pull/7/files.light.png'))
    const before = api.refs.get('projections-snapshots')
    // Snapshots claiming another pull request are refused before anything is written, as is the pull request's base.
    const claimed = await run(snapshots(8), {INPUT_BRANCH: 'projections-snapshots'})
    assert.match(claimed.stderr, /pull request #8 isn't the one run 300 ran for/u)
    const base = await run(snapshots(7), {INPUT_BRANCH: 'release'})
    assert.match(base.stderr, /release is pull request #7's own branch/u)
    // A run GitHub associates with two pull requests is ambiguous.
    const both = await run(
      snapshots(7),
      {INPUT_BRANCH: 'projections-snapshots'},
      {
        ...event,
        workflow_run: {...event.workflow_run, pull_requests: [{number: 7}, {number: 8}]},
      },
    )
    assert.match(both.stderr, /run 300 is associated with 2 pull requests, not one/u)
    assert.equal(api.refs.get('projections-snapshots'), before)
    assert.equal(api.refs.get('release'), undefined)
  } finally {
    api.close()
  }
})

test('when a base branch run triggered the comparison, publish takes the compared run from run-id', async () => {
  const head = repeatedSha('b')
  const own = {full_name: 'octo-org/delivery', owner: {login: 'octo-org'}}
  const compared = {
    id: 300,
    event: 'pull_request',
    repository: own,
    head_sha: head,
    head_branch: 'feature',
    head_repository: own,
    pull_requests: [{number: 7}],
  }
  const api = await fakeGitHub({
    pulls: {7: {number: 7, head: {sha: head, ref: 'feature', repo: own}, base: {ref: 'main'}}},
    runs: {300: compared},
  })
  try {
    const event = {
      repository: {default_branch: 'main'},
      workflow_run: {id: 100, event: 'push', repository: own, head_sha: repeatedSha('a'), head_branch: 'main', head_repository: own},
    }
    const directory = snapshotDirectory({kind: 'pull-request', number: 7, base: repeatedSha('a'), head, revision: repeatedSha('e')}, [
      ['files.light.png', 'light'],
    ])
    const run = inputs => publish(api, directory, event, inputs, {match: false, name: 'workflow_run'})
    const published = await run({INPUT_BRANCH: 'projections-snapshots', INPUT_RUN_ID: '300'})
    assert.equal(published.status, 0, published.stderr)
    assert.ok(api.trees.get(api.commits.get(api.refs.get('projections-snapshots')).tree).has('pull/7/files.light.png'))
    // Without it, the push run that triggered it is no pull request's, and nothing is published.
    const without = await run({INPUT_BRANCH: 'projections-snapshots'})
    assert.notEqual(without.status, 0)
    assert.match(without.stderr, /can't be published from this run/u)
    // run-id names a run only on a workflow_run event.
    const onPush = await publish(
      api,
      directory,
      {...event, after: repeatedSha('a'), ref: 'refs/heads/main'},
      {INPUT_RUN_ID: '300'},
      {match: false, name: 'push'},
    )
    assert.match(onPush.stderr, /run-id names the compared pull request run on a workflow_run event/u)
  } finally {
    api.close()
  }
})

test("the Action's deprecated snapshots inputs keep their behaviour until they are removed, and name what replaces them", async () => {
  const revision = repeatedSha('d')
  const api = await fakeGitHub({branches: {main: revision}})
  try {
    const push = snapshotDirectory({kind: 'push', ref: 'refs/heads/main', revision}, [['files.light.png', 'light']])
    const event = {repository: {default_branch: 'main'}}
    // snapshots-branch never redirects a push: snapshots-commit commits it to the default branch, as before.
    const deprecated = {
      INPUT_SNAPSHOTS_COMMIT: 'true',
      INPUT_SNAPSHOTS_PATH: 'docs/snapshots',
      INPUT_SNAPSHOTS_COMMIT_MESSAGE: 'Snapshots',
      INPUT_SNAPSHOTS_BRANCH: 'projections-snapshots',
    }
    const committed = await publish(api, push, event, deprecated)
    assert.equal(committed.status, 0, committed.stderr)
    assert.deepEqual([...api.trees.get(api.commits.get(api.refs.get('main')).tree).keys()], ['docs/snapshots/files.light.png'])
    assert.equal(api.commits.get(api.refs.get('main')).message, 'Snapshots')
    assert.equal(api.refs.get('projections-snapshots'), undefined)
    const off = await publish(api, push, event, {...deprecated, INPUT_SNAPSHOTS_COMMIT: 'false'})
    assert.match(off.stdout, /snapshots-commit is not true/u)
  } finally {
    api.close()
  }
  assert.deepEqual(deprecationWarnings({}), [])
  assert.deepEqual(deprecationWarnings({'snapshots-commit': 'false', 'snapshots-branch': ''}), [])
  const [warning, ...more] = deprecationWarnings({
    'snapshots-commit': 'true',
    'snapshots-path': 'docs/100%',
    'snapshots-branch': 'projections-snapshots',
  })
  assert.deepEqual(more, [])
  const text = warning.replaceAll('%0A', '\n').replaceAll('%25', '%')
  assert.match(text, /^::warning title=Projections: deprecated input::snapshots-commit, snapshots-path, snapshots-branch are deprecated/u)
  assert.match(text, /docs\/setup\/ci\.md#publishing-snapshots/u)
  // The example job carries the workflow's values over, quoted where YAML would read them otherwise.
  const {parse} = await import('yaml')
  const job = parse(text.slice(text.indexOf('publish:')))
  assert.deepEqual(job.publish.permissions, {contents: 'write'})
  // Each step keeps its event: pushes still go to the default branch, pull requests to the dedicated branch.
  assert.deepEqual(job.publish.steps, [
    {if: "github.event_name == 'push'", uses: 'githubnext/projections/publish@v0', with: {path: 'docs/100%'}},
    {if: "github.event_name == 'pull_request'", uses: 'githubnext/projections/publish@v0', with: {branch: 'projections-snapshots'}},
  ])
  const clean = value => value.replaceAll('%0A', '\n').replaceAll('%25', '%')
  const steps = values => parse(clean(deprecationWarnings(values)[0]).split('\n\n')[1] ?? '')?.publish?.steps
  // Values YAML would read as numbers stay strings, and a renamed artifact's snapshots are the ones downloaded.
  assert.deepEqual(steps({'snapshots-commit': 'true', 'snapshots-path': '1e3', 'artifact-name': 'architecture'}), [
    {
      if: "github.event_name == 'push'",
      uses: 'githubnext/projections/publish@v0',
      with: {'artifact-name': 'architecture-snapshots', path: '1e3'},
    },
  ])
  // A path or message without snapshots-commit never committed anything, so the replacement commits nothing either.
  assert.deepEqual(steps({'snapshots-path': 'docs', 'snapshots-branch': 'images'}), [
    {if: "github.event_name == 'pull_request'", uses: 'githubnext/projections/publish@v0', with: {branch: 'images'}},
  ])
  const [inert] = deprecationWarnings({'snapshots-path': 'docs'})
  assert.match(clean(inert), /snapshots-path is deprecated .* Without snapshots-commit, it does nothing: remove it\.$/u)
  // The comment input's replacement is the pull request workflow, which compares with the base branch.
  const [comment] = deprecationWarnings({comment: 'true'})
  const commentText = comment.replaceAll('%0A', '\n').replaceAll('%25', '%')
  assert.match(commentText, /::comment is deprecated .*githubnext\/projections\/comment@v0 through the pull request workflow/u)
  const workflow = parse(commentText.slice(commentText.indexOf('on:')))
  assert.deepEqual(workflow.on, {workflow_run: {workflows: ['Projections'], types: ['completed']}})
  assert.equal(workflow.jobs['pull-request'].uses, 'githubnext/projections/.github/workflows/pull-request.yml@v0')
  assert.deepEqual(workflow.jobs['pull-request'].permissions, {actions: 'read', contents: 'write', 'pull-requests': 'write'})
  assert.equal(deprecationWarnings({comment: 'true', 'snapshots-commit': 'true'}).length, 2)
})

test("the Action's presence reading gives the engine's answer on the shared corpus", () => {
  const corpus = JSON.parse(readFileSync(path.join(root, 'packages/schemas/fixtures/conformance.json'), 'utf8'))
  const cases = corpus.cases.filter(item => item.request.operation === 'presence' && item.expectedResult)
  assert.ok(cases.length > 0)
  // The summary reads one extraction's presence; the corpus holds it to the engine's through what each pair changed.
  const change = (before, after) =>
    ({'absent/present': 'added', 'present/absent': 'removed', 'absent/absent': 'absent', 'present/present': 'present'})[
      `${extractionPresence(before)}/${extractionPresence(after)}`
    ] ?? 'unknown'
  for (const {id, request, expectedResult} of cases) {
    assert.equal(change(request.before, request.after), expectedResult.change, id)
  }
})

test('the projection step writes each verification with its extraction, annotates its violations and fails only when it fails', async () => {
  const {failedVerifications, verificationAnnotations} = await import('../src/verification.mjs')
  const violation = {
    from: 'a',
    to: 'b',
    message: '`a` uses `b`: `ui` never reaches `db` (no-db).',
    evidence: {entities: ['a', 'b'], relationships: []},
  }
  const result = (rule, enforcement, extra = {}) => {
    const violations = extra.violations ?? (enforcement === 'pass' ? [] : [violation])
    return {
      rule,
      description: `The ${rule} rule.`,
      body: 'never',
      level: 'required',
      outcome: violations.length ? 'violation' : 'pass',
      coverage: 'complete',
      selected: 2,
      violations,
      enforcement,
      excepted: 0,
      unexcepted: violations.length,
      staleExceptions: [],
      looseExceptions: [],
      movedExceptions: [],
      pointer: '/rules/0',
      takesExceptions: true,
      ...extra,
    }
  }
  const verification = {
    format: 'projections.verification',
    version: 0,
    projection: 'services',
    revision: null,
    extraction: {digest: null, inputs: {}, canonicalInputs: true, completenessDeclared: false},
    rules: {path: '.github/projections/services/rules.yaml', digest: 'sha256:x'},
    exceptions: {current: true, recordedWith: null, extractor: null},
    selectors: {},
    enforcement: 'fail',
    results: [
      result('no-db', 'fail'),
      result('layers', 'pass', {staleExceptions: []}),
      result('tidy', 'fail', {violations: [], staleExceptions: ['/rules/2/exceptions/0']}),
    ],
  }
  assert.equal(validateVerification(verification), true, JSON.stringify(validateVerification.errors))
  const extraction = {format: 'projections.extraction'}
  const batch = {
    format: 'projections.batch',
    version: 0,
    operation: 'show',
    failed: 0,
    results: [
      {id: 'services', status: 'extracted', extraction, verification},
      {
        id: 'flags',
        status: 'extracted',
        extraction,
        verificationDiagnostics: [{code: 'RUNNER_ERROR', message: 'flags/rules.yaml is invalid'}],
      },
      {id: 'routes', status: 'extracted', extraction},
    ],
  }
  const subject = {kind: 'push', ref: 'refs/heads/main', revision: repeatedSha('c')}
  const options = {subject, repository: {id: 1, owner: 'o', name: 'r'}, run: {id: 1, attempt: 1}, cli: 'projections 0.0.0', trust: false}
  const {manifest, files} = splitBatch(batch, options)
  assert.equal(validateManifest(manifest), true, JSON.stringify(validateManifest.errors))
  assert.ok(files.has('verifications/services.json'))
  assert.deepEqual(manifest.projections[0].verification, {
    path: 'verifications/services.json',
    sha256: sha256(files.get('verifications/services.json')),
    enforcement: 'fail',
  })
  assert.equal(manifest.projections[1].verification.enforcement, 'fail')
  assert.equal(manifest.projections[2].verification, undefined)
  assert.equal(failedVerifications(manifest), 2)
  const verifications = new Map([['services', verification]])
  const annotations = verificationAnnotations(manifest, verifications)
  assert.deepEqual(annotations, [
    '::error file=.github/projections/services/rules.yaml,title=Rule no-db (services)::`a` uses `b`: `ui` never reaches `db` (no-db).',
    '::error file=.github/projections/services/rules.yaml,title=Rule tidy (services)::The exception at /rules/2/exceptions/0 matches no violation: the debt it recorded is gone, so remove it (projections enforce --record).',
    '::error title=Structural rules of flags::flags/rules.yaml is invalid',
  ])
  const summary = summaryMarkdown(manifest, new Map(), {verifications})
  assert.match(summary, /#### Structural rules/u)
  assert.match(summary, /❌ \x60services\x60: fail, 3 rules/u)
  // A rule nothing violates fails on its stale exception, and says so rather than `pass`.
  assert.match(summary, /\n {2}- ❌ \x60tidy\x60 \(required\): 1 stale exception\n/u)
  assert.match(
    summary,
    /The exception at \x60\/rules\/2\/exceptions\/0\x60 matches no violation: the debt it recorded is gone, so remove it/u,
  )
  assert.match(summary, /❌ \x60flags\x60: the rules couldn't be enforced/u)
})

test("the summary formats the CLI's prose as Markdown: code spans stay code, and the rest can't add markup", async () => {
  const violation = (message, extra = {}) => ({from: 'a', to: 'b', message, evidence: {entities: ['a', 'b'], relationships: []}, ...extra})
  const verification = {
    projection: 'workspace-dependencies',
    rules: {path: '.github/projections/workspace-dependencies/rules.yaml'},
    exceptions: {message: 'Recorded with `cargo-dependencies` 1; re-record them.'},
    results: [
      {
        rule: 'packages-follow-layers',
        level: 'required',
        outcome: 'violation',
        enforcement: 'fail',
        violations: [
          violation("`@acme/ui` depends on `@acme/reports`, which its row doesn't allow (packages-follow-layers).", {
            rejectedBy: {exception: '/rules/0/exceptions/1', why: 'it names `reports` *only* via `build`'},
          }),
          violation('`a \\` b` is <b>not</b> [a link](https://x.invalid) and `unclosed'),
          violation('`a``b \\` [click](https://example.invalid)` next'),
          violation('`@acme/api` depends on `@acme/db` (packages-follow-layers).', {
            exception: '/rules/0/exceptions/0',
            reason: 'Uses `db` *for now*',
          }),
        ],
      },
    ],
  }
  const manifest = {
    subject: {kind: 'push', ref: 'refs/heads/main', revision: repeatedSha('d')},
    run: {id: 1},
    projections: [
      {
        id: 'workspace-dependencies',
        status: 'extracted',
        path: 'projections/workspace-dependencies.json',
        notices: ['Read `package.json` from @octocat'],
        verification: {enforcement: 'fail'},
      },
      {
        id: 'flags',
        status: 'error',
        diagnostics: [{severity: 'error', code: 'RUNNER_ERROR', path: '', message: 'Missing `flags.yaml`'}],
        verification: {enforcement: 'fail', diagnostics: [{message: '`flags/rules.yaml` is invalid'}]},
      },
    ],
  }
  const summary = summaryMarkdown(manifest, new Map(), {verifications: new Map([['workspace-dependencies', verification]])})
  const line = pattern => summary.split('\n').find(text => text.includes(pattern))
  assert.equal(
    line('depends on \x60@\u2060acme/reports'),
    "    - \x60@\u2060acme/ui\x60 depends on \x60@\u2060acme/reports\x60, which its row doesn't allow \\(packages-follow-layers\\). The entry at \x60/rules/0/exceptions/1\x60 matches but doesn't accept it: it names \x60reports\x60 \\*only\\* via \x60build\x60.",
  )
  // A code span holding a backtick gets a longer fence; repository text outside code adds no markup; an unclosed
  // backtick is literal.
  assert.equal(line('is '), '    - \x60\x60a \x60 b\x60\x60 is \\<b\\>not\\</b\\> \\[a link\\]\\(https://x.invalid\\) and \\\x60unclosed')
  // The exception's reason is repository text, not prose: its backticks stay literal.
  assert.equal(
    line('@\u2060acme/db'),
    '  - \x60@\u2060acme/api\x60 depends on \x60@\u2060acme/db\x60 \\(packages-follow-layers\\). (Uses \\\x60db\\\x60 \\*for now\\*)',
  )
  // Adjacent code runs are one span, so a backtick inside one can't close the other and expose a link.
  assert.equal(line('click'), '    - \x60\x60ab \x60 [click](https://example.invalid)\x60\x60 next')
  assert.equal(line('re-record'), '  - Recorded with \x60cargo-dependencies\x60 1; re-record them.')
  assert.equal(line("couldn't be enforced"), "- ❌ \x60flags\x60: the rules couldn't be enforced: \x60flags/rules.yaml\x60 is invalid")
  assert.equal(line('RUNNER_ERROR'), '- \x60RUNNER_ERROR\x60: Missing \x60flags.yaml\x60')
  assert.equal(line('Read '), '> Read \x60package.json\x60 from @\u2060octocat')
  // No code span arrives escaped, which GitHub would show as literal backticks.
  assert.doesNotMatch(summary, /\\\x60@/u)
})

test("the Action reads prose as @githubnext/projections-schemas' proseSpans does", async () => {
  const {proseSpans} = await import('../src/prose.mjs')
  const shared = await import('@githubnext/projections-schemas')
  for (const text of ['plain', '`a` uses `b`', 'a \\` b `c \\\\ d`', '`unclosed', '``', 'trailing \\', '`a` and `b']) {
    assert.deepEqual(proseSpans(text), shared.proseSpans(text), text)
  }
})

test('a violation is annotated on the code the CLI located it at, so it shows in the diff', async () => {
  const {verificationAnnotations} = await import('../src/verification.mjs')
  const violation = (message, location) => ({message, evidence: {entities: [], relationships: []}, ...(location && {location})})
  const document = {
    rules: {path: 'service/.github/projections/api-usage/rules.yaml'},
    results: [
      {
        rule: 'no-okhttp',
        enforcement: 'fail',
        violations: [
          violation('Probe uses okhttp3', {path: 'service/src/main/java/Probe.java', line: 12}),
          violation('Client uses okhttp3', {path: 'service/src/main/java/Client.java'}),
          // Evidence that cites no file of the revision: the CLI records no location, so it stays on the rules file.
          violation('A model uses okhttp3'),
        ],
      },
    ],
  }
  const manifest = {projections: [{id: 'api-usage', verification: {enforcement: 'fail'}}]}
  const verifications = new Map([['api-usage', document]])
  const title = 'title=Rule no-okhttp (api-usage)'
  assert.deepEqual(verificationAnnotations(manifest, verifications), [
    `::error file=service/src/main/java/Probe.java,line=12,${title}::Probe uses okhttp3`,
    `::error file=service/src/main/java/Client.java,${title}::Client uses okhttp3`,
    `::error file=service/.github/projections/api-usage/rules.yaml,${title}::A model uses okhttp3`,
  ])
})

test('the Action reads a verification as @githubnext/projections-schemas does, on documents the rules evaluator made', async () => {
  const action = await import('../src/verification.mjs')
  const shared = await import('@githubnext/projections-schemas')
  const code = text => `\`${text}\``
  const results = Object.values(madeVerifications).flatMap(document => document.results)
  assert.ok(results.some(result => result.movedExceptions.length) && results.some(result => result.looseExceptions.length))
  // Unlike the shared reading, the Action's tolerates a result whose lists are missing.
  assert.deepEqual([action.exceptionFindings({}), action.unexceptedViolations({})], [[], []])
  for (const result of results) {
    assert.deepEqual(action.exceptionFindings(result), shared.exceptionFindings(result), result.rule)
    for (const finding of shared.exceptionFindings(result)) {
      assert.equal(action.exceptionAdvice(finding), shared.exceptionAdvice(finding))
      assert.equal(action.exceptionAdvice(finding, code), shared.exceptionAdvice(finding, code))
    }
    assert.deepEqual(action.unexceptedViolations(result), shared.unexceptedViolations(result))
    assert.equal(action.ruleOutcome(result), shared.ruleOutcome(result), result.rule)
    for (const violation of result.violations) {
      assert.equal(action.rejectionAdvice(violation, code, String), shared.rejectionAdvice(violation, code, String))
    }
  }
})

test('SARIF uploads only when asked, never from a fork, and then replaces the annotations', async () => {
  const {verificationAnnotations} = await import('../src/verification.mjs')
  const pullRequest = owner => ({pull_request: {head: {repo: {full_name: `${owner}/r`}}}})
  assert.equal(uploadsSarif(false, 'push', {}, 'o/r'), false)
  assert.equal(uploadsSarif(true, 'push', {}, 'o/r'), true)
  assert.equal(uploadsSarif(true, 'pull_request', pullRequest('o'), 'o/r'), true)
  assert.equal(uploadsSarif(true, 'pull_request', pullRequest('fork'), 'o/r'), false)

  const verification = structuredClone(madeVerifications.exceptions)
  verification.exceptions.message = 'The exceptions were recorded with another extractor.'
  const located = verification.results[0].violations.find(violation => !violation.exception)
  located.location = {path: 'packages/ui, dashboard/db.ts', line: 3}
  const batch = {
    format: 'projections.batch',
    version: 0,
    operation: 'show',
    failed: 0,
    results: [
      {id: 'services', status: 'extracted', extraction: {format: 'projections.extraction'}, verification},
      {
        id: 'flags',
        status: 'extracted',
        extraction: {format: 'projections.extraction'},
        verificationDiagnostics: [{code: 'RUNNER_ERROR', message: 'invalid'}],
      },
    ],
  }
  const subject = {kind: 'push', ref: 'refs/heads/main', revision: repeatedSha('c')}
  const options = {subject, repository: {id: 1, owner: 'o', name: 'r'}, run: {id: 1, attempt: 1}, cli: 'projections 0.0.0', trust: false}
  const {manifest} = splitBatch(batch, options)
  const verifications = new Map([['services', verification]])
  // A violation is annotated where the CLI located it; the rest stay on the rules file.
  const annotations = verificationAnnotations(manifest, verifications)
  assert.ok(annotations.some(line => line.startsWith('::error file=packages/ui%2C dashboard/db.ts,line=3,title=Rule ui-never-uses-db')))
  assert.ok(annotations.some(line => line.startsWith(`::error file=${verification.rules.path},title=Rule ui-never-uses-db`)))
  // Uploaded as SARIF, only what SARIF doesn't carry remains.
  assert.deepEqual(verificationAnnotations(manifest, verifications, {sarif: true}), [
    `::warning file=${verification.rules.path},title=Exceptions of services::The exceptions were recorded with another extractor.`,
  ])
})

test('annotations and the summary say to record a moved exception, not remove it, and why an exception rejected a violation', async () => {
  const {verificationAnnotations} = await import('../src/verification.mjs')
  const verification = madeVerifications.exceptions
  const batch = {
    format: 'projections.batch',
    version: 0,
    operation: 'show',
    failed: 0,
    results: [{id: 'services', status: 'extracted', extraction: {format: 'projections.extraction'}, verification}],
  }
  const subject = {kind: 'push', ref: 'refs/heads/main', revision: repeatedSha('c')}
  const options = {subject, repository: {id: 1, owner: 'o', name: 'r'}, run: {id: 1, attempt: 1}, cli: 'projections 0.0.0', trust: false}
  const {manifest} = splitBatch(batch, options)
  const verifications = new Map([['services', verification]])
  const annotations = verificationAnnotations(manifest, verifications)
  const rule = id => annotations.filter(line => line.includes(`title=Rule ${id} (services)`)).map(line => line.split('::').at(-1))
  assert.deepEqual(rule('ui-never-uses-db'), [
    '\x60ui-dashboard\x60 depends on \x60db\x60 directly (ui-never-uses-db). The UI reaches the database only through the API.',
    "\x60ui-reports\x60 depends on \x60db\x60 directly (ui-never-uses-db). The UI reaches the database only through the API. The entry at /rules/0/exceptions/1 matches but doesn't accept it: a relationship of the violation is outside the entry's \x60via\x60.",
    '\x60ui-settings\x60 depends on \x60db\x60 directly (ui-never-uses-db). The UI reaches the database only through the API.',
    'The exception at /rules/0/exceptions/2 matches no violation: the debt it recorded is gone, so remove it (projections enforce --record).',
    'The exception at /rules/0/exceptions/3 names items the extraction declares renamed (ui-old → ui-dashboard); projections enforce --record moves it, keeping its reason.',
  ])
  assert.match(
    rule('no-network')[0],
    /The entry at \/rules\/1\/exceptions\/0 matches but doesn't accept it: 2 violations on \x60api\x60, more than the budget of 1\.$/u,
  )
  assert.deepEqual(rule('few-dependencies'), [
    'The budget at /rules/2/exceptions/0 is above the violations it covers: lower it (projections enforce --record).',
  ])
  const summary = summaryMarkdown(manifest, new Map(), {verifications})
  assert.match(
    summary,
    /The exception at \x60\/rules\/0\/exceptions\/3\x60 names items the extraction declares renamed \(\x60ui-old\x60 → \x60ui-dashboard\x60\); \x60projections enforce --record\x60 moves it/u,
  )
  assert.doesNotMatch(summary, /exceptions\/3\x60 matches no violation/u)
  assert.match(summary, /The entry at \x60\/rules\/0\/exceptions\/1\x60 matches but doesn't accept it/u)
})
