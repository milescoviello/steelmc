# Packages

`nfpm.yaml` makes the .deb, .rpm and Arch packages on the releases page. The recipes here build from source, for places that only take those:

- `aur/steelmc` builds a release for the AUR, and `aur/steelmc-git` the newest commit on main.
- `rpm/steelmc.spec` builds a release for Fedora, on Copr, and for openSUSE.
- `debian/` builds one for Debian 13, Ubuntu 26.04 and newer. Older ones have a Rust that's too old.

[openSUSE's Build Service](https://build.opensuse.org) makes a repository for each of Arch, Debian, Ubuntu and openSUSE. It has no internet while it builds, so `obs.sh FOLDER` puts together a source with every crate inside, and the recipes that go with it. Copr takes the same source and spec.

A release changes `pkgver` in `aur/steelmc/PKGBUILD` and `Version` in `rpm/steelmc.spec` along with the version everywhere else; a test fails if one is left behind. The release workflow then builds every recipe, installs what it made, and keeps what to publish with its run: `obs` for the Build Service and Copr, `aur` for the AUR.

## Publishing a release

```
gh run download RUN -n obs -D obs
gh run download RUN -n aur -D aur
```

**The Build Service** takes an account and its `osc`:

```
osc checkout home:milescoviello steelmc && cd home:milescoviello/steelmc
rm -f steelmc-*.tar.gz && cp ../../obs/* . && osc addremove && osc commit -m "0.1.3"
```

**Copr** takes a Fedora account and `copr-cli`:

```
rpmbuild -bs --define "_sourcedir $PWD/obs" --define "_srcrpmdir $PWD" obs/steelmc.spec
copr-cli build steelmc steelmc-*.src.rpm
```

**The AUR** takes an account with an SSH key. `steelmc-git` only changes when its recipe does.

```
git clone ssh://aur@aur.archlinux.org/steelmc.git
cp aur/steelmc/{PKGBUILD,.SRCINFO,steelmc.install} steelmc/
cd steelmc && git add -A && git commit -m "0.1.3-1" && git push
```
