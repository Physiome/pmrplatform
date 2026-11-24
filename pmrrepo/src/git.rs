use camino::Utf8Path;
use gix::{
    bstr::{BStr, BString, join},
    objs::{
        tree::{Entry, EntryKind, EntryRef},
        Data, Kind, TreeRefIter,
    },
    prelude::FindExt,
    ObjectDetached, Repository, ThreadSafeRepository,
};
use pmrcore::{
    git::util::is_binary,
    repo::{ArchiveFormat, FileInfo, TreeEntryInfo, TreeInfo},
};
use std::io::{Write, Seek};

use crate::error::PmrRepoError;

#[derive(Clone, Debug)]
pub struct GitHandle {
    repo: ThreadSafeRepository,
}

impl GitHandle {
    pub fn new(repo_dir: &Utf8Path) -> Result<Self, PmrRepoError> {
        let repo = gix::open::Options::isolated()
            .open_path_as_is(true)
            .open(&repo_dir)?;
        Ok(Self {
            repo,
        })
    }

    fn repo(&self) -> Repository {
        self.repo.to_thread_local()
    }

    pub fn find_commit(
        &self,
        commit_id: impl Into<String>,
    ) -> Result<GitCommitHandle, PmrRepoError> {
        let commit_id = commit_id.into();

        let repo = self.repo();
        let obj = repo.rev_parse_single(commit_id.as_str())?.object()?;
        Ok(GitCommitHandle {
            git_handle: self.clone(),
            commit: obj.detach(),
        })
    }
}

#[derive(Clone, Debug)]
pub struct GitCommitHandle {
    git_handle: GitHandle,
    commit: ObjectDetached,
}

impl GitCommitHandle {
    fn repo(&self) -> Repository {
        self.git_handle.repo()
    }

    pub fn archive(
        &self,
        out: impl Write + Seek,
        format: ArchiveFormat,
        tree_prefix: Option<&str>,
        extra_entries: impl IntoIterator<Item = (String, Vec<u8>)>,
    ) -> Result<(), PmrRepoError> {
        let repo = self.repo();
        let commit = self.commit.clone().attach(&repo).try_into_commit()?;
        let tree = commit.tree()?;
        let (mut stream, _) = repo.worktree_stream(tree.id)?;
        for (path, src) in extra_entries.into_iter() {
            stream.add_entry(gix::worktree::stream::AdditionalEntry {
                id: gix::hash::ObjectId::null(gix::hash::Kind::Sha1),
                mode: gix::object::tree::EntryKind::Blob.into(),
                relative_path: path.into(),
                source: gix::worktree::stream::entry::Source::Memory(src),
            });
        }
        let modification_time = self.timestamp()?;
        let options = gix::worktree::archive::Options {
            format: format.into(),
            modification_time,
            tree_prefix: tree_prefix.map(|s| format!("{s}/").into()),
        };
        Ok(repo.worktree_archive(
            stream,
            out,
            gix::progress::Discard,
            &std::sync::atomic::AtomicBool::default(),
            options,
        )?)
    }

    pub fn blob(&self, path: impl Into<BString>) -> Result<Option<Vec<u8>>, PmrRepoError> {
        let path = path.into();
        let repo = self.repo();
        let commit = self.commit.clone().attach(&repo).try_into_commit()?;
        let tree = commit.tree()?;
        if let Some(entry) = tree.lookup_entry(path.split(|c| c == &b'/'))? {
            Ok(Some(entry.object()?
                .try_into_blob()?
                .take_data()
            ))
        } else {
            Ok(None)
        }
    }

    pub fn commit_id(&self) -> String {
        self.commit.id.to_hex().to_string()
    }

    pub fn timestamp(&self) -> Result<i64, PmrRepoError> {
        let repo = self.repo();
        Ok(self.commit
            .clone()
            .attach(&repo)
            .try_into_commit()?
            .time()?
            .seconds
        )
    }

    // pub fn lookup<I, P>(&self, path: I) -> Result<Option<Entry>, PmrRepoError>
    pub fn lookup<I>(&self, path: I) -> Result<Option<GitLookupHandle>, PmrRepoError>
    where
        I: AsRef<BStr>,
    {
        let repo = self.repo();
        let commit = self.commit.clone().attach(&repo).try_into_commit()?;
        let tree = commit.tree()?;
        let path = path.as_ref();
        if path.is_empty() {
            // Synthesize the root tree entry.
            return Ok(Some(GitLookupHandle {
                commit_handle: self.clone(),
                entry: Entry {
                    mode: EntryKind::Tree.into(),
                    filename: "".into(),
                    oid: tree.id,
                },
                head: path.into(),
                tail: None,
            }));
        }

        let buf = &mut repo.empty_reusable_buffer();
        buf.extend_from_slice(&tree.data);
        let mut components = path.split(|s| s == &b'/').peekable();
        let mut data = Data::new(buf, Kind::Tree, self.commit.id.kind());

        let result = loop {
            // First parts of this logic is essentially from gix::objs::tree::next_entry.
            if !data.kind.is_tree() {
                break None;
            }

            let Some(component) = components.next() else {
                break None;
            };

            let Some(entry) = TreeRefIter::from_bytes(data.data, data.object_hash)
                .filter_map(std::result::Result::ok)
                .find(|entry| component.eq(entry.filename))
            else {
                break None;
            };

            if components.peek().is_none() {
                break Some(entry);
            } else {
                match entry.mode.kind() {
                    EntryKind::Commit => break Some(entry),
                    _ => data = repo.find(&entry.oid.to_owned(), buf)?,
                }
            }
        };
        let tail = components.peek()
            .is_some()
            .then(|| join(b"/", components.collect::<Vec<&[u8]>>()));
        let head = &path[..path.len() - tail.as_ref().map(<Vec<u8>>::len).unwrap_or(0)];

        Ok(result.map(|e| {
            GitLookupHandle {
                commit_handle: self.clone(),
                entry: e.into(),
                head: head.into(),
                tail: tail.map(Into::into),
            }
        }))
    }
}

#[derive(Clone, Debug)]
pub struct GitLookupHandle {
    commit_handle: GitCommitHandle,
    entry: Entry,
    head: BString,
    tail: Option<BString>,
}

impl GitLookupHandle {
    fn repo(&self) -> Repository {
        self.commit_handle.repo()
    }

    // TODO This really is for resolving into a target within some resolved submodule.
    pub fn tail(&self) -> Option<&BString> {
        self.tail.as_ref()
    }

    pub fn try_into_tree_handle(self) -> Option<GitTreeHandle> {
        if self.entry.mode.kind() != EntryKind::Tree {
            return None;
        }
        let repo = self.repo();
        repo.find_tree(self.entry.oid)
            .ok()
            .map(|tree| GitTreeHandle {
                commit_handle: self.commit_handle,
                tree: tree.detach(),
                path: self.head,
            })
    }

    pub fn try_into_blob_handle(self) -> Option<GitBlobHandle> {
        if self.entry.mode.kind() != EntryKind::Blob {
            return None;
        }
        let repo = self.repo();
        repo.find_blob(self.entry.oid)
            .ok()
            .map(|blob| GitBlobHandle {
                commit_handle: self.commit_handle,
                blob: blob.detach(),
                path: self.head,
            })
    }
}

#[derive(Clone, Debug)]
pub struct GitTreeHandle {
    commit_handle: GitCommitHandle,
    tree: ObjectDetached,
    path: BString,
}

impl GitTreeHandle {
    fn repo(&self) -> Repository {
        self.commit_handle.repo()
    }

    pub fn path(&self) -> &BStr {
        self.path.as_ref()
    }

    pub fn into_tree_info(self) -> Result<TreeInfo, PmrRepoError> {
        let repo = self.repo();
        let tree = self.tree
            .attach(&repo)
            .try_into_tree()?;
        let tree = tree.decode()?;
        let timestamp = self.commit_handle.timestamp()?;

        Ok(TreeInfo {
            filecount: tree.entries.len() as u64,
            entries: tree
                .entries
                .into_iter()
                .map(|entry| TreeEntryInfo {
                    filemode: entry.mode.kind().as_octal_str().to_string(),
                    kind: entry.mode.as_str().to_string(),
                    id: entry.oid.to_string(),
                    name: entry.filename.to_string(),
                    timestamp,
                    file_info: entry_ref_to_file_info(&repo, &entry),
                })
                .collect(),
        })
    }
}

fn entry_ref_to_file_info(repo: &Repository, entry: &EntryRef<'_>) -> Option<FileInfo> {
    if entry.mode.is_blob() {
        let blob = repo.find_blob(entry.oid).ok()?;
        let size = blob.data.len() as u64;
        let binary = is_binary(&blob.data);
        let mime_type = mime_guess::from_path(&entry.filename.to_string())
            .first_raw()
            .unwrap_or("application/octet-stream")
            .to_string();
        Some(FileInfo { size, binary, mime_type })
    } else {
        None
    }
}

#[derive(Clone, Debug)]
pub struct GitBlobHandle {
    commit_handle: GitCommitHandle,
    blob: ObjectDetached,
    path: BString,
}

impl GitBlobHandle {
    fn repo(&self) -> Repository {
        self.commit_handle.repo()
    }

    pub fn into_file_info(self) -> Result<FileInfo, PmrRepoError> {
        let repo = self.repo();
        let blob = self.blob.attach(&repo).try_into_blob()?;
        let size = blob.data.len() as u64;
        let binary = is_binary(&blob.data);
        let mime_type = mime_guess::from_path(&self.path.to_string())
            .first_raw()
            .unwrap_or("application/octet-stream")
            .to_string();
        Ok(FileInfo { size, binary, mime_type })
    }
}
