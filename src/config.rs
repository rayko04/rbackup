use std::{fs::File, path::Path};

use serde::{Serialize, Deserialize};

//struct to store config file information
#[derive(Serialize, Deserialize)]
pub struct RepositoryConfig {
    pub version:    u32,
    pub hash_algo:  String,
    pub created_at: u64,
}

//write into config file
pub fn write_config(config: &RepositoryConfig, file: &mut File) -> Result<(), std::io::Error>{

    serde_json::to_writer(file, config)?;
    Ok(())
}

//read from config file
pub fn read_config(path: &Path) -> Result<RepositoryConfig, std::io::Error> {

    let file = File::open(path.to_path_buf().join("config"))?;
    let config: RepositoryConfig = serde_json::from_reader(&file)?;
    Ok(config)
}
