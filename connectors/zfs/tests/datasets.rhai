zfs::ensure_dataset("tank/volume", #{ mountpoint: "none" });

zfs::ensure_dataset("tank/volume/photos", #{ mountpoint: "/srv/photos" });
zfs::ensure_property("tank/volume/photos", "quota", "200G");

zfs::ensure_dataset("tank/volume/scratch", #{ mountpoint: "/srv/scratch" });
