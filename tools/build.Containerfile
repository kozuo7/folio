# Folio build/test environment. Rootless podman; nothing is installed on the host.
FROM registry.fedoraproject.org/fedora:44
RUN dnf -y install --setopt=install_weak_deps=False \
      rust cargo rustfmt clippy gcc gcc-c++ make pkgconf-pkg-config \
      nodejs npm \
      webkit2gtk4.1-devel gtk3-devel libsoup3-devel openssl-devel \
      librsvg2-devel libappindicator-gtk3-devel javascriptcoregtk4.1-devel \
      xorg-x11-server-Xvfb xdotool ImageMagick dbus-x11 mesa-dri-drivers \
      google-noto-sans-fonts google-noto-sans-mono-fonts google-noto-sans-cjk-fonts \
      file sqlite rpm-build git which procps-ng \
    && dnf clean all
# WebKitWebDriver ships only in webkitgtk6.0 on Fedora; used by GUI tests, not by the app.
RUN dnf -y install --setopt=install_weak_deps=False webkitgtk6.0 && dnf clean all
ENV CARGO_HOME=/work/.cache/cargo npm_config_cache=/work/.cache/npm
WORKDIR /work
