# Long jobs, here and on other computers

An agent can start a long command, such as a training run, and end its session. Pulsar sends the command to a **place**, watches it, and brings the results back. A place is this computer, another computer over SSH, or a Slurm cluster. You connect each place once. Nobody asks you for each job.

Each job runs in a closed box. No agent gets a key, an address or a user name.

## Connect a place

Do this in a terminal. An agent session cannot. The first word is a nickname, and agents read only that. Take one that does not name the computer.

**This computer**

```bash
pulsar place add desk --project owner/name --gpus 1
```

**Another computer over SSH**

1. Make a user for pulsar there, without `sudo` and without your files. Give it a key of its own. This is advice, and the best lock that you can add.
2. Write a `Host` for it in `~/.ssh/config`. Test it: `ssh my-host` must work.
3. Connect it:

```bash
pulsar place add gpu-1 --ssh my-host --folder '~/pulsar-jobs' --project owner/name --gpus 1
```

**A Slurm cluster**

1. Put an Apptainer image file on the cluster, in a folder that its compute nodes can read.
2. Read its hash there: `sha256sum /path/torch.sif`.
3. Connect it:

```bash
pulsar place add big --slurm --ssh my-cluster --folder /scratch/me/pulsar-jobs \
  --account ABC_123 --partition gpu --image torch=/path/torch.sif@sha256:<hash> \
  --project owner/name --hours 12 --gpus 1
```

`place add` writes the file, signs in, and runs a small test job. The test tries to leave the box, and prints one line for each thing that the box must hold back. A place takes no job before each line says `pass`. On a cluster the test waits in the queue: `pulsar place list` shows the result later.

Quote a `~` as above, so that it means the home folder there and not the one here. A place over SSH or Slurm without `--folder` gets `~/pulsar-jobs`. When the path of the folder holds the name of the user there, `pulsar place add` says that a job can read it.

## Limits, and who may use a place

A place has five limits: `jobs`, `hours`, `gpus`, `gpu_hours_week` and `disk_gb`. A place that lacks one takes no job. `place add` writes all five, and names each value: 1 job, 24 hours, 1 GPU (0 when it finds none), 60 GPU hours a week, and 100 GB or half of the free disk when that is less. `--jobs` and `--hours` set two of them.

To see or change the limits of a place:

```bash
pulsar place limit gpu-1
pulsar place limit gpu-1 hours=12 gpus=2
```

With no value it shows each limit, what it means, and each one that is missing. With `name=value` words it changes these in one step, and shows each one before and after. One wrong word changes nothing. The other settings of the file stay, and the place needs no new test. It writes the file anew, so of your comments only those at its head stay.

A job keeps the time and the disk that its place allowed when it began. A job that runs goes on, and the next job gets the new limit. While a job is at the place, a lower `result_gb` is refused, because it would drop the job's results: wait for its end, or stop it. A lower `hours` or `disk_gb` is refused too while a job from before pulsar kept these numbers is there. A limit below the share of a repository is allowed, and the command names that repository.

A repository takes nothing from a place before it has a **share**. `--project` of `place add` gives the named repository the whole of the place. For another repository, or for a place from an older version:

```bash
pulsar place allow gpu-1 owner/name
```

It asks for each limit that the file lacks, then for the share: jobs at the same time, and GPU hours in 7 days. Enter takes the value in brackets. It writes the file anew, so of your comments only those at its head stay. A repository that used its share waits, and another one goes on. A job that asks for more GPU hours than the share or the place gives in 7 days is refused at once. The limits of the place hold for all of them together, on each computer for itself.

While the record of a job is damaged, no place takes a job. `pulsar place list` names the record. Look what runs at the place, then remove the folder of that record.

**Logins that end.** Some computers give a login for some hours only, or ask for a second factor.

1. Get the login the way the owner of the computer says.
2. Run `pulsar place login gpu-1`. The program `ssh` asks its questions in your terminal. Pulsar keeps the open connection, and stores nothing that you type.
3. When the connection ends, the page says that the place needs a login. Do the two steps again. Jobs that run there go on meanwhile.

## The real test of a place

```sh
pulsar place test gpu-1 --real
```

The test of the box runs one short job. With `--real`, pulsar also tries what real work needs, with jobs of its own:

| Step | It passes when |
|---|---|
| The box holds back what it must | each line of the test says `pass` |
| A job from its start to its result | a file goes there, and comes back with the same digest |
| A job whose line is cut while it runs | pulsar closes its connection and opens none for 30 seconds, and the job's whole result comes after that |
| A job that is stopped while it runs | it ends as stopped, and no process of it is left there. On a cluster: the queue has none of it |

A place of kind `here` has no line to cut, so the third step says `not done`.

At the end it prints a **report**: the date, the version, the kind of the place, and one line for each step. It names no host, address, user, account, partition, folder or nickname, so you can paste it into an issue. What the place and `ssh` say stays above it, on your terminal.

- It takes about 2 minutes on an idle computer over SSH. On a cluster each job waits in the queue first, 60 minutes at most: `--wait <minutes>` changes that. `--cut <seconds>` changes how long the line is cut.
- While the line is cut, other jobs at this place are not seen either. They go on.
- The limits in the file of the place hold for these jobs. They go to the place that you name, also when no repository has a share there yet.
- **Ctrl-C** stops the job that runs, and the report says what stays at the place. Then run the command again.
- After a line that was cut, a login that asks you something asks you again.
- `--gpus <n>` gives each job so many GPUs.

## The box

| `--box` | Where | A job uses |
|---|---|---|
| `bwrap` | the default for this computer and for SSH | the programs of that computer. `--programs <folder>` opens one more, such as a toolchain |
| `docker`, `podman` | this computer and SSH | an image that you named: `--image small=busybox@sha256:<digest>` |
| `apptainer` | a cluster | an image file that you named, with its hash |

- An image is pinned, so nobody can change what is in it later. `docker images --digests` shows the digest. For an image that you built, take its id: `docker image inspect --format '{{.Id}}' <name>`. Pulsar never fetches an image: run `docker pull` there first.
- Only a container has a limit of memory and of processes. With `bwrap`, a job can fill the memory of the computer.
- The home folder of a job is a new one in its own folder. It can write there.
- An NVIDIA GPU works in Docker with an image that has glibc, such as one made from Debian or Ubuntu. An Alpine image has none, so `nvidia-smi` fails there.
- `--data corpus=/data/corpus` lets jobs read that folder, as `/data/corpus`. They cannot change it.
- A job has no network. `--network` opens it, and a job can then send away all that it reads. You type the nickname to allow that. After a change of the file, `pulsar place test` asks again, and no job goes there before.

## A loop whose runs are jobs

A research loop (`pulsar loop`, [design.md](design.md)) can run each try as a job, so that a try may take hours. Its plan says so in `## Loop`:

```
- Longest try: 3 hours
- Job: gpus 1, gpu_gb 16, image small
```

`Longest try` is the estimate of the job. `Job: yes` asks for nothing special. The other parts are `cpus`, `memory_gb`, `data train+val` and `place`, with the meaning that they have at `pulsar job start`.

- **A job runs a commit.** So `--try` commits the change and pushes it, then starts the job. The session ends, and the issue waits as `blocked`.
- **A later session judges it** with `pulsar loop <n> --judge`. A better number starts a second job of the same commit. Only a try that is better twice stays. The commit of each other try is taken off the branch.
- **A job is not lost with its name.** Before a job starts, the row of the try gets a tag, and the name of the job carries it. A session can end before the row names the job, or GitHub can refuse that write. Then the job goes on, and the next `--judge` asks the runner for the job with that tag, writes its name into the row, and starts no second one.
- **"I do not know" is never "no job".** The answer to a start can be lost, or can say that the runner failed. Then the row and the commit of the try stay, and `--judge` asks by the tag. A damaged record of a job can be of any name, so while there is one and no other job has the tag, `--judge` changes nothing. It says what to do with the record.
- **Only its own job counts.** The job must have run the commit of the try, for this issue, with the command of the plan. A job that failed, was stopped, ran out of time or gave no number is a crashed try.
- **A run that changes what measures it gives no number**, so its try is crashed, as in a session. The job compares the files of `Measured by` before and after the command: their contents, their modes and links, and the inode and change time of each file and link. So a file that the run changed and put back counts too. The box needs `find`, `sha256sum`, `readlink`, `sort`, `uniq`, `stat` and `sleep` for that: without them a job gives no number, and its log says so. A file that the run adds there, such as a cache, does not count. A process that the command leaves running is not held: it can still write after the comparison, until the box ends.
- **The command prints the number** on its standard output, as in a session. The job gets only what git tracks, so none of `Measured by` may be a file that git ignores.
- **The limits hold.** A job waits in the queue while a limit or the repository's share is used up. The notebook says why, and no try fails by it.
- **A stop or a pause starts no further job.** In a pause nothing is judged either. `--judge` works again after it.

## The file of a place

It is `~/.config/pulsar/places/<nickname>.toml`, and only you can read it. Change its limits with `pulsar place limit`. Change the rest by hand, then run `pulsar place test <nickname>`. A job that runs keeps the time and the disk it began with. A `result_gb` that you lower by hand can drop its results. No repository can name a place or change one. With a fault in the file, the place is not used, and `pulsar place list` says why.

```toml
kind = "ssh"                    # here, ssh, slurm
about = "One GPU. Free at night."   # agents read this line
public_log = false              # true: the end of a log goes on the issue, also of a public repository

[private]                       # no agent reads this
ssh = "my-host"
folder = "~/pulsar-jobs"
hide = ["my-group"]             # more words to take out of each text

[box]
kind = "docker"
network = false
[box.images]
torch = "registry.example/torch@sha256:<digest>"

[data]
corpus = "/data/corpus"

[limits]                        # jobs, hours, disk_gb, gpus and gpu_hours_week must be there
jobs = 1                        # at the same time. Above 0, as hours and disk_gb are
hours = 24                      # for one job
gpus = 1                        # for one job, 0 means none. cpus and memory_gb: 0 or no line is no limit
gpu_hours_week = 60             # 0 means none
disk_gb = 200                   # for one job
result_gb = 2                   # what comes back from one job. No line: 2

[shares."owner/name"]           # one for each repository that may use the place
jobs = 1                        # at the same time
gpu_hours_week = 20             # in 7 days, 0 means none
```

`places/order.toml` in the same folder says which place comes first: `order = ["gpu-1", "big"]`. A table `[projects]` gives one repository an order of its own: `"owner/name" = ["big"]`. When the first place is full or away, the next one gets the job.

| Command | Does |
|---|---|
| `pulsar place list` | Each place: ready, needs a login, or what is wrong |
| `pulsar place test <nickname>` | Tests the box again. `--gpus <n>` and `--image <name>` choose with what. `--real` runs [real jobs](#the-real-test-of-a-place) too |
| `pulsar place allow <nickname> <owner/name>` | Lets a repository use a place, with its share |
| `pulsar place limit <nickname> [<limit>=<number>]` | Shows the limits of a place, or changes some |
| `pulsar place login <nickname>` | Signs in |
| `pulsar place remove <nickname>` | Forgets it, and closes the connection. What lies there stays |
| `pulsar job list`, `show`, `log`, `result` | The jobs of this computer; one of them |
| `pulsar job stop <id>`, `stop --all` | Ends a job, or all of them |

The [control page](control-page.md) shows the jobs and the places of all your computers, under "Work". There you can stop a job, or ask an agent how it goes. The page reads nicknames only.

`pulsar pause` starts no new job. It ends none: it says how many go on.

## What an agent can and cannot do there

It can:

- See the nickname, your line `about`, the limits, the GPUs, and the names of the images and the data.
- Start a command on a commit of its own work branch that is on GitHub. Only files that git tracks go there.
- Look at the jobs of its own repository, read their logs and take their results. An agent that writes code can stop them too.

It cannot:

- See the address, the user, the account or a folder of the place. Pulsar takes these words out of logs, errors and results. A file that holds one and cannot be cleaned stays with you, in the folder `held` beside the results.
- Choose the options of the box, of `ssh` or of `sbatch`.
- Use another image, data, network or place than your file names, or go past its limits. When the agent names no memory and no number of CPUs, your limit is given. `bwrap` cannot hold these two: only a container or the cluster does.

**A job ends** at 1.5 times the hours that the agent estimated, or at your limit, whichever comes first. The place ends it. When it does not, this computer ends it 5 minutes later. Its issue is `blocked` meanwhile, and goes back into the queue at the end.

**The issue** gets the state, the time and the job's id. In a private repository it also gets the name, the commit, the place and the way to the results. The log goes to no issue: an agent reads it with `pulsar job log <id>`, and you with the same command on this computer. The line `public_log = true` in the file of the place puts the last lines on the issue, in a public repository too.

The logs and the results lie on the computer that started the job. An agent on another computer sees the issue only.

With no new line in the log for an hour, it goes back too, and the job runs on.

**A place that does not answer** loses no job. After 3 days without a word the job counts as `lost`. A login that ended does not count. A job whose results are here is never `lost`: when its place goes silent before the clean-up, the job closes after an hour, and its folder stays there. Pulsar never starts a job a second time by itself.

What holds a job, and what does not: [safety.md](safety.md#a-job-in-its-box).
