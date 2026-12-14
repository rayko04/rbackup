# rbackup

A local file backup and snapshot utility written in Rust.

`rbackup` creates file-level backups using content-addressed object storage. It organizes backups into snapshots, deduplicates identical file contents, supports restoration and integrity verification, and provides garbage collection for removing unreferenced objects.

The project is designed as a lightweight command-line backup utility, with a focus on correctness, efficient storage, and learning practical Rust systems programming.

## Features

- **Snapshot-based backups** — Each backup operation creates a separate snapshot.
- **Content-addressed storage** — Files are stored using their SHA-256 hash as their object identifier.
- **Deduplication** — Identical file contents share the same stored object, even across different snapshots.
- **Incremental backups** — Subsequent backups reuse existing objects instead of storing duplicate file contents.
- **Snapshot management** — List, inspect, and delete snapshots.
- **File restoration** — Restore files and directory structures from a snapshot.
- **Integrity verification** — Verify stored objects against their SHA-256 identifiers.
- **Garbage collection** — Identify and remove objects that are no longer referenced by any snapshot.
- **Dry-run garbage collection** — Preview which objects would be removed before executing garbage collection.
- **Repository validation** — Validate repository structure and configuration before performing operations.
- **Repository locking** — Coordinate concurrent `rbackup` operations using shared and exclusive locks.
- **Command-line help** — Argument parsing, command help, and version information provided by Clap.

## Requirements

- Rust toolchain (Rust and Cargo)
- A Unix-like operating system (developed and tested primarily on Linux)

The project uses Cargo for dependency management and building.

## Installation

Clone the repository:

```bash
git clone https://github.com/rayko04/rbackup.git
cd rbackup
```

Build the project:

```bash
cargo build --release
```

The compiled executable will be available at:

```text
target/release/rbackup
```

You can run it directly:

```bash
./target/release/rbackup --help
```

Alternatively, run it through Cargo during development:

```bash
cargo run -- --help
```

## Usage

The general command structure is:

```bash
rbackup <COMMAND> [OPTIONS]
```

To see available commands:

```bash
rbackup --help
```

To see the options for a particular command:

```bash
rbackup <COMMAND> --help
```

### 1. Initialize a repository

Create a new backup repository:

```bash
rbackup init ~/backups/myrepo
```

This initializes the repository with the required configuration file and directory structure.

### 2. Create a backup

Back up a directory:

```bash
rbackup backup ~/Documents --repo ~/backups/myrepo
```

Each successful backup creates a new snapshot.

Files are scanned, hashed, and stored as objects. If an object with the same hash already exists, it is reused rather than stored again.

### 3. List snapshots

Display all available snapshots:

```bash
rbackup snapshots --repo ~/backups/myrepo
```

### 4. Inspect a snapshot

Display information about a particular snapshot:

```bash
rbackup inspect <SNAPSHOT_ID> --repo ~/backups/myrepo
```

Replace `<SNAPSHOT_ID>` with an ID obtained from the snapshots command.

### 5. Restore a snapshot

Restore a snapshot into a destination directory:

```bash
rbackup restore <SNAPSHOT_ID> --repo ~/backups/myrepo --target ~/restored
```

The restore operation reconstructs the directory structure and restores stored file contents.

Existing destination files are not overwritten.

### 6. Verify a snapshot

Check the integrity and availability of the objects referenced by a snapshot:

```bash
rbackup verify <SNAPSHOT_ID> --repo ~/backups/myrepo
```

Verification checks object contents against their expected SHA-256 identifiers.

The verification process reports object states such as:

- `OK` — Object exists and its content matches the expected hash.
- `CORRUPTED` — Object content does not match its expected hash.
- `MISSING` — Referenced object does not exist.
- `INACCESSIBLE` — Object could not be verified, for example because it could not be accessed or its identifier is invalid.

Verification continues across entries when individual objects cannot be checked.

### 7. Delete a snapshot

Delete a snapshot:

```bash
rbackup delete <SNAPSHOT_ID> --repo ~/backups/myrepo
```

Deleting a snapshot removes its manifest. It does not immediately delete the objects referenced by that snapshot.

This is intentional: an object may still be referenced by other snapshots.

Use garbage collection to remove objects that are no longer needed.

### 8. Garbage collection

Preview objects that are no longer referenced by any snapshot:

```bash
rbackup gc --repo ~/backups/myrepo --dry-run
```

Execute garbage collection:

```bash
rbackup gc --repo ~/backups/myrepo
```

Garbage collection examines snapshot manifests, determines which objects are still referenced, and removes unreferenced objects.

The dry-run option allows you to review the planned cleanup before making changes.

## Repository Structure

A typical repository looks like this:

```text
myrepo/
├── config
├── objects/
│   ├── 0a...
│   ├── 1b...
│   └── ...
├── snapshots/
│   ├── 1760000000-1234-0.json
│   ├── 1760000100-1234-1.json
│   └── ...
├── tmp/
└── .rbackup.lock
```

### `config`

Contains repository configuration in JSON format.

Example:

```json
{
  "version": 1,
  "hash_algo": "sha256",
  "created_at": 1760000000
}
```

The configuration records:

| Field | Description |
|---|---|
| `version` | Repository format version |
| `hash_algo` | Hashing algorithm used for objects |
| `created_at` | Repository creation timestamp |

The current repository format uses version `1` and SHA-256.

### `objects/`

Contains the actual backed-up file contents.

Each object is identified by the SHA-256 hash of its content:

```text
objects/<SHA256_HASH>
```

The hash acts as the object's identifier.

This content-addressed approach enables deduplication. If two files have identical contents, they produce the same object identifier and can share the same stored object.

### `snapshots/`

Contains snapshot manifests in JSON format.

Each backup operation creates one snapshot manifest describing the backed-up directory structure and the objects associated with its files.

A snapshot records information such as:

- Snapshot ID
- Original source directory
- Creation timestamp
- File and directory entries
- Entry types
- File sizes and metadata where available
- Object identifiers for stored files

### `tmp/`

Used for temporary files during object and snapshot creation.

Temporary files are used before their final placement in the repository.

### `.rbackup.lock`

Used for repository locking.

It coordinates concurrent `rbackup` operations and helps prevent conflicting modifications to repository data.

The lock file is persistent and should not be manually deleted while the repository is in use.

## How It Works

### 1. Scanning

When a backup is requested, `rbackup` scans the source directory and collects entries.

Entries represent files, directories, symbolic links, and other filesystem entry types.

### 2. Hashing

Regular file contents are read incrementally rather than loaded entirely into memory.

The SHA-256 algorithm generates a hash for each file.

This hash becomes the file's object identifier.

### 3. Object storage

The file content is written into the repository's object storage.

If an object with the same identifier already exists, the existing object is reused.

This avoids storing identical content multiple times.

### 4. Snapshot creation

After processing the source entries, `rbackup` creates a snapshot manifest.

The manifest records the directory structure and references the corresponding objects.

Each backup operation creates a separate snapshot.

### 5. Restoration

During restoration, the snapshot manifest is read and validated.

Directories are recreated, and file contents are reconstructed from their corresponding objects.

Existing files are not overwritten.

### 6. Verification

Verification recalculates the SHA-256 hash of stored objects and compares it with the expected object identifier.

This helps detect missing or corrupted backup data.

### 7. Garbage collection

Deleting a snapshot does not immediately remove its objects.

Garbage collection determines which objects are still referenced by the remaining snapshots and removes those that are no longer needed.

## Storage Design

`rbackup` uses a content-addressed storage model.

Instead of storing a separate copy of every file in every snapshot, it stores file contents as objects identified by their SHA-256 hashes.

For example:

```text
Snapshot A:
    file1.txt -> hash_123
    file2.txt -> hash_456

Snapshot B:
    file1.txt -> hash_123
    file3.txt -> hash_789
```

Both snapshots reference the same object for `file1.txt`.

The repository therefore stores:

```text
objects/
├── hash_123
├── hash_456
├── hash_789
```

This provides storage deduplication across snapshots.

The snapshot manifests retain the information needed to reconstruct the original directory structures.

## Concurrency and Repository Safety

Repository operations use file locking through `fs2`.

Two lock modes are used:

| Lock type | Purpose |
|---|---|
| Shared lock | Operations that read repository data |
| Exclusive lock | Operations that modify repository data |

Shared locks allow compatible read operations to run concurrently.

Exclusive locks prevent other cooperating `rbackup` processes from accessing the repository while a modifying operation is running.

The repository also uses:

- Repository structure validation
- Configuration validation
- Unique temporary filenames
- `create_new` for temporary-file creation
- Hard-link-based placement to avoid overwriting existing objects or snapshots
- Snapshot path validation to reject unsafe absolute and parent-directory paths

These mechanisms help protect repository consistency during normal operations.

## Project Structure

The source code is organized into modules according to their responsibilities.

| Module | Responsibility |
|---|---|
| `main.rs` | Application entry point |
| `cli.rs` | Command-line parsing and command handlers |
| `entry.rs` | Filesystem entry data structures |
| `scanner.rs` | Directory scanning |
| `repository.rs` | Repository initialization, validation, and locking |
| `config.rs` | Repository configuration |
| `backup.rs` | Object creation, backup operations, verification, and garbage collection |
| `manifest.rs` | Snapshot creation, reading, validation, and deletion |
| `restore.rs` | Snapshot restoration |

The implementation separates filesystem operations, repository management, snapshot metadata, and CLI handling to keep responsibilities organized.

## Dependencies

The project uses the following Rust crates:

| Crate | Purpose |
|---|---|
| `clap` | Command-line argument parsing |
| `serde` | Serialization and deserialization |
| `serde_json` | JSON configuration and snapshot manifests |
| `sha2` | SHA-256 hashing |
| `hex` | Hash encoding and decoding |
| `fs2` | Filesystem locking |

See `Cargo.toml` for the complete dependency list and versions.

## Development

Build the project:

```bash
cargo build
```

Run tests:

```bash
cargo test
```

Run Clippy:

```bash
cargo clippy -- -D warnings
```

Check formatting:

```bash
cargo fmt --check
```

Apply formatting:

```bash
cargo fmt
```

Build an optimized release executable:

```bash
cargo build --release
```

## Current Limitations

`rbackup` is an evolving backup utility. The current implementation has some limitations:

- It is primarily developed for Linux and has not been established as fully cross-platform.
- Symbolic links are recognized during scanning and represented in snapshot metadata, but symbolic-link restoration is not implemented.
- Existing destination files are not overwritten during restoration.
- It does not provide encryption for stored backup objects.
- Repository locks coordinate `rbackup` processes; they do not prevent unrelated programs from modifying repository files.
- It is a local repository-based utility and does not currently provide remote storage or network synchronization.
- It does not provide a graphical interface or background scheduling service.

Always test backups and restoration using disposable data before relying on the tool for important files.

## Design Goals

The project aims to demonstrate practical systems programming in Rust through:

- Filesystem traversal and metadata handling
- Efficient file I/O and streaming
- Content-addressed storage
- Cryptographic hashing
- Serialization and deserialization
- Error handling and resource management
- File locking and concurrent access coordination
- Snapshot-based data management
- Data integrity verification
- CLI application design

## License

This project is licensed under the MIT License.
See the [LICENSE](LICENSE) file for details.

---

**rbackup** — A Rust-based local backup and snapshot utility.
