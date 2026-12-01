//! The certificate authority of the trial, and the certificate it gives Keycloak.
//!
//! `openssl` runs in the image of the database, which the trial pulls anyway, as the
//! owner of the folder, with no network and no capability. It works in a folder of the
//! container's memory, and only what is kept is copied to the host's folder: the
//! authority's certificate, Keycloak's certificate and Keycloak's key. The authority's
//! key is never in the host's folder, not even for the time of the script, and goes with
//! the container when a command of the script fails; nothing but this trial's fvoci
//! trusts the certificate.

use std::path::PathBuf;

use anyhow::{Result, ensure};

use super::Work;
use super::keycloak::HOST;
use crate::steps::capture;

/// Where the script works, in the container's memory.
const MEMORY_FOLDER: &str = "type=tmpfs,destination=/ca";

/// Makes the authority (valid for a day), a key and a certificate for [`HOST`] signed by
/// it, in [`MEMORY_FOLDER`], and copies out what is kept. The host's name is the
/// certificate's only name, and it may serve a server and nothing else.
const SCRIPT: &str = r#"set -eu
umask 077
cd /ca
openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj "/CN=fvoci trial authority" \
  -addext "basicConstraints=critical,CA:TRUE,pathlen:0" \
  -addext "keyUsage=critical,keyCertSign,cRLSign" \
  -keyout ca.key -out ca.pem
openssl req -newkey rsa:2048 -nodes -subj "/CN=$HOST" -keyout server.key -out server.csr
printf 'subjectAltName=DNS:%s\nbasicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature,keyEncipherment\nextendedKeyUsage=serverAuth\n' "$HOST" > extensions.cnf
openssl x509 -req -in server.csr -CA ca.pem -CAkey ca.key -CAcreateserial -days 1 \
  -extfile extensions.cnf -out server.pem
install -m 644 ca.pem server.pem /work/
install -m "$KEY_MODE" server.key /work/
"#;

/// The files of the authority and of Keycloak's certificate, in the step's folder.
#[derive(Debug)]
pub(super) struct Authority {
    folder: PathBuf,
}

impl Authority {
    /// Makes the authority and the certificate in the step's `pki` folder.
    ///
    /// # Errors
    ///
    /// Fails if the container that runs `openssl` does not end well.
    pub(super) fn make(work: &Work) -> Result<Self> {
        let folder = work.pki();
        let user = format!("{}:{}", work.uid, work.gid);
        let mount = format!("type=bind,source={},target=/work", folder.display());
        let host = format!("HOST={HOST}");
        let key_mode = format!("KEY_MODE={:o}", work.secret_mode());
        let made = capture(
            "docker",
            &[
                "run",
                "--rm",
                "--user",
                &user,
                "--network",
                "none",
                "--cap-drop",
                "ALL",
                "--security-opt",
                "no-new-privileges:true",
                "--mount",
                &mount,
                // Where the authority's key is made, and stays.
                "--mount",
                MEMORY_FOLDER,
                // Over the image's volume, which would otherwise be left anonymous.
                "--mount",
                "type=tmpfs,destination=/var/lib/postgresql",
                "--env",
                &host,
                "--env",
                &key_mode,
                "--entrypoint",
                "sh",
                "postgres:18",
                "-c",
                SCRIPT,
            ],
        )?;
        ensure!(
            made.succeeded,
            "the authority of the trial was not made: {}",
            made.error
        );
        let authority = Self { folder };
        ensure!(
            authority.ca_file().is_file()
                && authority.certificate().is_file()
                && authority.key().is_file()
                && !authority.folder.join("ca.key").exists(),
            "the authority's files are not as the script leaves them"
        );
        Ok(authority)
    }

    /// The authority's certificate, which fvoci trusts and the browsers' `curl` is given.
    pub(super) fn ca_file(&self) -> PathBuf {
        self.folder.join("ca.pem")
    }

    /// Keycloak's certificate, signed by the authority.
    fn certificate(&self) -> PathBuf {
        self.folder.join("server.pem")
    }

    /// Keycloak's key.
    fn key(&self) -> PathBuf {
        self.folder.join("server.key")
    }

    /// The folder that Keycloak reads its certificate and key from.
    pub(super) fn folder(&self) -> &std::path::Path {
        &self.folder
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_script_makes_the_authority_key_in_memory_and_copies_it_nowhere() {
        assert!(MEMORY_FOLDER.ends_with("destination=/ca"));
        assert!(
            SCRIPT.contains("\ncd /ca\n"),
            "it works in the memory folder"
        );
        assert!(
            !SCRIPT.contains("/work/ca"),
            "nothing of the authority is written to the host"
        );
        assert!(
            !SCRIPT.contains("cd /work"),
            "it never works in the host's folder"
        );
        let copied: Vec<&str> = SCRIPT
            .lines()
            .filter(|line| line.starts_with("install "))
            .collect();
        assert_eq!(copied.len(), 2, "the certificates, and Keycloak's key");
        assert!(
            copied.iter().all(|line| !line.contains("ca.key")),
            "the authority's key is not among what is copied: {copied:?}"
        );
    }

    #[test]
    fn the_script_names_the_host_and_makes_a_certificate_that_serves_and_nothing_else() {
        assert!(
            SCRIPT.contains("subjectAltName=DNS:%s"),
            "the host is the certificate's name"
        );
        assert!(
            SCRIPT.contains("CA:FALSE"),
            "the certificate is no authority"
        );
        assert!(SCRIPT.contains("serverAuth"), "it serves, and nothing else");
    }
}
