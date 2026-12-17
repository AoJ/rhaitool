let config = json::read("/etc/storage.json");

zfs::ensure_dataset(config.parent, #{ mountpoint: "none" });

for volume in config.volumes {
    let dataset = config.parent + "/" + volume.name;

    zfs::ensure_dataset(dataset, #{ mountpoint: volume.mountpoint });
    if volume.quota != () {
        zfs::ensure_property(dataset, "quota", volume.quota);
    }
}
