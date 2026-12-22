# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Localhost TLS certificate and Bearer token provisioning for NOCA controllers."""

from __future__ import annotations

import datetime as dt
import ipaddress
import os
import secrets
import subprocess
from dataclasses import dataclass
from pathlib import Path

from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import rsa
from cryptography.x509.oid import ExtendedKeyUsageOID, NameOID


@dataclass(frozen=True)
class NocaCredentials:
    cred_dir: Path
    token_file: Path
    cert_file: Path
    key_file: Path
    ca_file: Path

    @property
    def token(self) -> str:
        return (
            self.token_file.read_text(encoding="utf-8").strip().splitlines()[0].strip()
        )

    def env_dict(self) -> dict[str, str]:
        return {
            "NOCA_SERVICE_AUTH_TOKEN_FILE": str(self.token_file.resolve()),
            "NOCA_SERVICE_TLS_CERT_FILE": str(self.cert_file.resolve()),
            "NOCA_SERVICE_TLS_KEY_FILE": str(self.key_file.resolve()),
            "NOCA_SERVICE_TLS_CA_FILE": str(self.ca_file.resolve()),
            "NOCA_SERVICE_AUTH_PUBLIC_DOCS": "false",
        }


def _restrict_windows_acl(path: Path) -> None:
    """Restrict file/folder permissions to the current Windows user without flashing a console."""
    if os.name != "nt":
        return
    user = os.environ.get("USERNAME")
    if not user:
        return
    try:
        subprocess.run(
            ["icacls", str(path), "/inheritance:r", "/grant:r", f"{user}:(F)"],
            check=False,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            creationflags=subprocess.CREATE_NO_WINDOW,
        )
    except OSError:
        pass


def _cert_still_valid(cert_path: Path, min_days_remaining: int = 3) -> bool:
    if not cert_path.is_file():
        return False
    try:
        cert = x509.load_pem_x509_certificate(cert_path.read_bytes())
        now = dt.datetime.now(dt.timezone.utc)
        not_after = cert.not_valid_after_utc
        return not_after > now + dt.timedelta(days=min_days_remaining)
    except Exception:
        return False


def ensure_credentials(cred_dir: Path, force_rotate: bool = False) -> NocaCredentials:
    """Create (or reuse) localhost TLS cert/key and bearer token for NOCA services."""
    existed_dir = cred_dir.is_dir()
    cred_dir.mkdir(parents=True, exist_ok=True)
    if not existed_dir or force_rotate:
        _restrict_windows_acl(cred_dir)

    token_file = cred_dir / "service-auth-token"
    cert_file = cred_dir / "server-cert.pem"
    key_file = cred_dir / "server-key.pem"
    ca_file = cert_file  # Self-signed localhost leaf cert acts as client trust anchor

    need_cert = force_rotate or not (
        cert_file.is_file() and key_file.is_file() and _cert_still_valid(cert_file)
    )
    need_token = force_rotate or not (
        token_file.is_file() and token_file.read_text(encoding="utf-8").strip()
    )

    if need_cert:
        private_key = rsa.generate_private_key(public_exponent=65537, key_size=3072)
        subject = issuer = x509.Name(
            [x509.NameAttribute(NameOID.COMMON_NAME, "localhost")]
        )
        now = dt.datetime.now(dt.timezone.utc)
        cert = (
            x509.CertificateBuilder()
            .subject_name(subject)
            .issuer_name(issuer)
            .public_key(private_key.public_key())
            .serial_number(x509.random_serial_number())
            .not_valid_before(now - dt.timedelta(minutes=5))
            .not_valid_after(now + dt.timedelta(days=30))
            .add_extension(
                x509.SubjectAlternativeName(
                    [
                        x509.DNSName("localhost"),
                        x509.IPAddress(ipaddress.IPv4Address("127.0.0.1")),
                    ]
                ),
                critical=False,
            )
            .add_extension(
                x509.BasicConstraints(ca=False, path_length=None), critical=True
            )
            .add_extension(
                x509.ExtendedKeyUsage([ExtendedKeyUsageOID.SERVER_AUTH]),
                critical=False,
            )
            .sign(private_key, hashes.SHA256())
        )
        key_file.write_bytes(
            private_key.private_bytes(
                encoding=serialization.Encoding.PEM,
                format=serialization.PrivateFormat.PKCS8,
                encryption_algorithm=serialization.NoEncryption(),
            )
        )
        cert_file.write_bytes(cert.public_bytes(serialization.Encoding.PEM))
        _restrict_windows_acl(key_file)
        _restrict_windows_acl(cert_file)

    if need_token:
        token_file.write_text(secrets.token_urlsafe(32) + "\n", encoding="utf-8")
        _restrict_windows_acl(token_file)

    return NocaCredentials(
        cred_dir=cred_dir,
        token_file=token_file,
        cert_file=cert_file,
        key_file=key_file,
        ca_file=ca_file,
    )
