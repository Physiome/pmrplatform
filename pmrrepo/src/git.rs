use camino::{Utf8Path, Utf8PathBuf};
use gix::{
    bstr::BString,
    ObjectDetached, ThreadSafeRepository,
};
use pmrcore::repo::ArchiveFormat;
use std::io::{Write, Seek};

use crate::error::PmrRepoError;

#[derive(Clone)]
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

    pub fn find_commit(
        &self,
        commit_id: impl Into<String>,
    ) -> Result<GitCommitHandle, PmrRepoError> {
        let commit_id = commit_id.into();

        let repo = self.repo.to_thread_local();
        let obj = repo.rev_parse_single(commit_id.as_str())?.object()?;
        Ok(GitCommitHandle {
            git_handle: self.clone(),
            commit: obj.detach(),
        })
    }
}

#[derive(Clone)]
pub struct GitCommitHandle {
    git_handle: GitHandle,
    commit: ObjectDetached,
}

impl GitCommitHandle {
    pub fn archive(
        &self,
        out: impl Write + Seek,
        format: ArchiveFormat,
        tree_prefix: Option<&str>,
        extra_entries: impl IntoIterator<Item = (String, Vec<u8>)>,
    ) -> Result<(), PmrRepoError> {
        let repo = self.git_handle.repo.to_thread_local();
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
        let repo = self.git_handle.repo.to_thread_local();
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
        let repo = self.git_handle.repo.to_thread_local();
        Ok(self.commit
            .clone()
            .attach(&repo)
            .try_into_commit()?
            .time()?
            .seconds
        )
    }
}
