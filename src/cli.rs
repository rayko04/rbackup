use crate::{
    backup::create_manifest, manifest::{convert_to_snapshot, create_snaps}, repository::{
        check_repo_exists, create_repo, validate_path, validate_repo
    }, scanner::scan_path,
};

use std::{env, eprintln, fs, path::{self, PathBuf}, println};

//Extract path. 
//Path is borrowed immutable, so using PathBuf
//Path is to PathBuf like str is to String
fn extract_repo(arg: &str) -> PathBuf {
    PathBuf::from(arg)
}

//run init cmd
fn run_init(args: &[String]) -> Result<(), std::io::Error>  {
    //first index stores the path of executable
    if args.len() != 3 {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "Invalid Arguments\nUsage: rbackup init <path>"));
    }

    //convert to absolute path
    let repo_path = path::absolute(extract_repo(&args[2]))?; 

    //check for validity of path
    validate_path(&repo_path)?;

    //record existing repo structure beforehand
    let existed_path = check_repo_exists(&repo_path)?;

    //initialize repo
    create_repo(&repo_path, &existed_path)?;
    Ok(())
}

//run backup cmd
fn run_backup(args: &[String]) -> Result<(), std::io::Error> {
    //first index stores the path of executable
    if args.len() != 5 {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "Invalid Arguments\nUsage: rbackup backup <src-root> --repo <dest-root>"));
    }

    //convert to absolute path
    let source_root = path::absolute(extract_repo(&args[2]))?;

    //validate source (allow using symlinks to a dir in src)
    if !fs::metadata(&source_root)?.is_dir() {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "Source Path is not a directory"));
    }

    //check for repo flag
    let repo_path = if args[3] == "--repo" && args[4] != "" {
        //convert to absolute path
        path::absolute(extract_repo(&args[4]))?
    } else {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "Invalid Arguments\nUsage: rbackup backup <src-root> --repo <dest-root>"));
    };

    //validate repo
    if repo_path.starts_with(&source_root) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "Invalid repo path: Repo cannot exist within source path"));
    }

    validate_repo(&repo_path)?; 

    //get entries
    let entries =scan_path(&source_root, &source_root)?; 
    let manifests = create_manifest(&entries, &repo_path, &source_root)?;
    let snapshot = convert_to_snapshot(&source_root, manifests)?;
    create_snaps(&snapshot, &repo_path)?;
    Ok(())
}

pub fn run() {
    //read arguments and convert into a vector of strings
    let args: Vec<String> = env::args().collect();

    //first index stores the path of executable
    if args.len() < 2 {
        println!("No Arguments Provided.");
        println!("Usage: rbackup <arg>");
        return;
    }

    //check for 'init' cmd
    if args[1] == "init" {
        if let Err(e) = run_init(&args) {
            eprintln!("{e}");
        };
        //check for backup cmd
    } else if args[1] == "backup" {
        if let Err(e) = run_backup(&args)  {
            eprintln!("{e}");
        };
    } else {
        println!("Invalid Arguments.");
        println!("Usage: rbackup <cmd>");
        return;
    };
}
