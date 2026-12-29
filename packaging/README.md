# Packages

`nfpm.yaml` makes the .deb, .rpm and Arch packages on the releases page. The recipes here build from source, for places that only take those:

- `aur/steelmc` builds a release for the AUR, and `aur/steelmc-git` the newest commit on main.
- `rpm/steelmc.spec` builds a release for Copr, Fedora's place for packages that aren't in Fedora itself.

A release changes `pkgver` in `aur/steelmc/PKGBUILD` and `Version` in `rpm/steelmc.spec` along with the version everywhere else; a test fails if one is left behind. The release workflow then builds both recipes, installs what they made, and keeps what to publish with its run.

## Publishing a release

The AUR takes an account with an SSH key. Its files, with the tag's checksum filled in:

```
gh run download RUN -n aur -D aur
git clone ssh://aur@aur.archlinux.org/steelmc.git
cp aur/steelmc/{PKGBUILD,.SRCINFO,steelmc.install} steelmc/
cd steelmc && git add -A && git commit -m "0.1.3-1" && git push
```

`steelmc-git` only changes when its recipe does.

Copr takes a Fedora account, and a project with internet access during builds turned on, since cargo fetches the crates:

```
gh run download RUN -n copr -D copr
copr-cli build steelmc copr/steelmc-*.src.rpm
```
