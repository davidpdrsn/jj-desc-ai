# jj-desc-ai

Generate Jujutsu commit messages using Claude.

## Usage

```
jj-desc-ai [OPTIONS] [REVSET]
```

### Examples

Describe the current commit:

```
jj-desc-ai
```

Describe a specific commit:

```
jj-desc-ai abc123
```

Describe a range of commits:

```
jj-desc-ai 'abc::xyz'
```

Describe all commits without messages:

```
jj-desc-ai --empty
```

Describe commits without messages in a range:

```
jj-desc-ai --empty 'trunk()..@'
```

## Undo

After running, the tool prints an undo command:

```
jj op restore <operation-id>
```
