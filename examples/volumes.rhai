let config = json::read("/etc/storage.json");

for volume in config.volumes {
    zfs::ensure_dataset(volume.dataset);
    zfs::ensure_property(volume.dataset, "mountpoint", volume.mountpoint);
    if volume.quota != () {
        zfs::ensure_property(volume.dataset, "quota", volume.quota);
    }
}
