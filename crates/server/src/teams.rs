//! The accounts that projects are under, and who may do what in them.
//!
//! Everybody has an account of their own, and teams have one with several people. Whatever changes who is in an account also writes
//! the entry of the account. So of two such changes at the same moment one has to look again, and a team is never without an owner.

use serde::{Deserialize, Serialize};

use crate::{
    accounts::{Accounts, Somebody, now},
    api::{Invitation, Invite, Invited, Me, Member, Mine, NewTeam, People, Role},
    http::Refused,
    limits::is_old,
    runs::clock,
    secret::{hash, random},
    store::{Found, changed, new, removed},
};
use everytest_protocol::{PluginError, storage::Change};

/// How long an invitation is good for, in seconds.
const INVITED_FOR: u64 = 7 * 24 * 60 * 60;
/// How an invitation is made for somebody whose name nowhere is known. Whoever has the link can accept it.
const MAIL: &str = "mail";
pub const LONGEST: usize = 39;
/// Addresses of the server's own pages.
const RESERVED: &[&str] = &["account", "join", "new-team", "runs", "sign-in", "v1"];

#[derive(Serialize, Deserialize)]
pub struct Account {
    name: String,
    /// Who it belongs to, or who made the team.
    by: String,
    is_team: bool,
    people: usize,
    owners: usize,
}

#[derive(Serialize, Deserialize)]
struct Membership {
    role: Role,
    /// In milliseconds since 1970, so that people stay in the order in which they came.
    since: u64,
}

/// The way from a person to their accounts. What they may do there is in the [`Membership`] only.
#[derive(Serialize, Deserialize)]
struct In {}

#[derive(Serialize, Deserialize)]
struct Invitee {
    who: String,
    how: String,
    role: Role,
    by: String,
    made: u64,
}

pub fn account_key(account: &str) -> String {
    format!("account/{account}")
}

fn member_key(account: &str, person: &str) -> String {
    format!("member/{account}/{person}")
}

fn in_key(person: &str, account: &str) -> String {
    format!("in/{person}/{account}")
}

fn invitation_key(account: &str, id: &str) -> String {
    format!("invitation/{account}/{id}")
}

/// The same whether it is not there or not theirs, so that nobody can find out which names there are by asking.
fn unknown(account: &str) -> Refused {
    Refused::not_found(format!("there is no {account}, or you are not in it"))
}

fn no_invitation() -> Refused {
    Refused::not_found("this invitation is over, was used or was taken back")
}

/// Whether an account can be called that.
fn is_good(id: &str) -> bool {
    is_short(id) && !RESERVED.contains(&id)
}

/// Whether something can be called that in an address.
pub fn is_short(id: &str) -> bool {
    let is_known = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    let is_long = !id.is_empty() && id.len() <= LONGEST;
    is_long && id.chars().all(is_known) && !id.starts_with('-') && !id.ends_with('-')
}

/// The name of an account that is close to the name of a person.
fn close_to(name: &str) -> String {
    let words: Vec<_> = name.split(|c: char| !c.is_ascii_alphanumeric()).filter(|word| !word.is_empty()).collect();
    let mut id = words.join("-").to_ascii_lowercase();
    // Leaves room for a number.
    id.truncate(LONGEST - 6);
    let id = id.trim_end_matches('-');
    if id.is_empty() { "somebody".into() } else { id.into() }
}

pub fn milliseconds(seconds: u64) -> u64 {
    seconds * 1000
}

/// Who pays for an account with their minutes. A team that is made again under another name goes on with those of the first.
fn purse(account: &Account) -> String {
    format!("{}/{}", account.by, if account.is_team { "team" } else { "own" })
}

impl Accounts {
    /// Where the minutes of an account are counted, and whether whoever made it has been at a service for long enough.
    pub async fn purse(&self, account: &str) -> Result<Option<(String, bool)>, PluginError> {
        let Some(found) = self.store.read::<Account>(account_key(account)).await? else { return Ok(None) };
        let maker = self.store.read::<Somebody>(format!("person/{}", found.value.by)).await?;
        let is_proven =
            maker.is_some_and(|maker| maker.value.ways.iter().any(|way| is_old(way.since.unwrap_or(maker.value.since), now())));
        Ok(Some((purse(&found.value), is_proven)))
    }

    /// The account that a new person gets, and them in it.
    pub async fn own_account(&self, person: &str, name: &str) -> Result<Vec<Change>, PluginError> {
        let close = close_to(name);
        let mut id = close.clone();
        let mut number = 1;
        while !is_good(&id) || self.store.read::<Account>(account_key(&id)).await?.is_some() {
            number += 1;
            id = format!("{close}-{number}");
        }
        let account = Account { name: name.to_owned(), by: person.to_owned(), is_team: false, people: 1, owners: 1 };
        Ok(begun(&id, &account))
    }

    async fn somebody(&self, person: &str) -> Result<Found<Somebody>, Refused> {
        let gone = || Refused::unauthorized("you are not signed in here. Run `everytest login`");
        self.store.read(format!("person/{person}")).await?.ok_or_else(gone)
    }

    pub async fn me(&self, me: String) -> Result<Me, Refused> {
        let somebody = self.somebody(&me).await?.value;
        let mut accounts = Vec::new();
        for (id, _) in self.store.list::<In>(&in_key(&me, "")).await? {
            // Gone since the list was made, if one of them is missing.
            let Some(account) = self.store.read::<Account>(account_key(&id)).await? else { continue };
            let Some(member) = self.store.read::<Membership>(member_key(&id, &me)).await? else { continue };
            let Account { name, is_team, people, .. } = account.value;
            let (used, of) = self.minutes(&id).await?;
            accounts.push(Mine { id, name, own: !is_team, role: member.value.role, people, used, of });
        }
        accounts.sort_by_key(|account| !account.own);
        Ok(Me { id: me, name: somebody.name, accounts, can_make_team: somebody.made.is_none() })
    }

    /// The account and what `me` is in it, if they are at least `needed`.
    pub async fn enter(&self, me: &str, account: &str, needed: Role) -> Result<Found<Account>, Refused> {
        // Read before the member: who writes this version of it knows that nobody was taken out since.
        let found = self.store.read(account_key(account)).await?.ok_or_else(|| unknown(account))?;
        let member = self.store.read::<Membership>(member_key(account, me)).await?.ok_or_else(|| unknown(account))?;
        if member.value.role < needed {
            let needed = if needed == Role::Owner { "an owner" } else { "a member" };
            return Err(Refused::forbidden(format!("only {needed} of {account} can do this")));
        }
        Ok(found)
    }

    /// The same for what only makes sense in a team.
    async fn enter_team(&self, me: &str, account: &str) -> Result<Found<Account>, Refused> {
        let found = self.enter(me, account, Role::Owner).await?;
        if !found.value.is_team {
            return Err(Refused::conflict(format!("{account} is your own account. Make a team to work with others")));
        }
        Ok(found)
    }

    pub async fn make_team(&self, me: &str, team: NewTeam) -> Result<Mine, Refused> {
        let NewTeam { id, name } = team;
        if !is_good(&id) {
            let rule = format!("a name has small letters, digits and -, and at most {LONGEST} of them");
            return Err(Refused::invalid(format!("a team cannot be called {id:?}: {rule}, and is no address of this server")));
        }
        let name = name.map(|name| name.trim().to_owned()).filter(|name| !name.is_empty()).unwrap_or_else(|| id.clone());
        if name.chars().count() > 60 {
            return Err(Refused::invalid("the name of a team can have 60 letters"));
        }
        loop {
            let Found { value: mut somebody, version } = self.somebody(me).await?;
            if let Some(made) = &somebody.made {
                return Err(Refused::conflict(format!("you have made the team {made} already, and one person can make one")));
            }
            if self.store.read::<Account>(account_key(&id)).await?.is_some() {
                return Err(Refused::conflict(format!("the name {id} is taken")));
            }
            somebody.made = Some(id.clone());
            let account = Account { name: name.clone(), by: me.to_owned(), is_team: true, people: 1, owners: 1 };
            let mut changes = begun(&id, &account);
            changes.push(changed(format!("person/{me}"), version, &somebody));
            if self.store.write(changes).await? {
                let (used, of) = self.minutes(&id).await?;
                return Ok(Mine { id, name, own: false, role: Role::Owner, people: 1, used, of });
            }
        }
    }

    /// Removes a team and everything in it.
    pub async fn end_team(&self, me: &str, account: &str) -> Result<(), Refused> {
        loop {
            let found = self.enter_team(me, account).await?;
            let held = changed(account_key(account), found.version, &found.value);
            let mut last = vec![removed(account_key(account), found.version)];
            let mut others = Vec::new();
            for (person, member) in self.store.list::<Membership>(&member_key(account, "")).await? {
                let changes = if person == me { &mut last } else { &mut others };
                changes.push(removed(member_key(account, &person), member.version));
                if let Some(is_in) = self.store.read::<In>(in_key(&person, account)).await? {
                    changes.push(removed(in_key(&person, account), is_in.version));
                }
            }
            for (id, invitation) in self.store.list::<Invitee>(&invitation_key(account, "")).await? {
                others.push(removed(invitation_key(account, &id), invitation.version));
            }
            others.extend(self.without_projects(account).await?);
            others.extend(self.without_repositories(account).await?);
            // Before the team, as another one may get its name. A run that begins now makes the write fail.
            self.forget_runs(account, None).await?;
            last.extend(self.without_count(account).await?);
            last.extend(self.without_names(&purse(&found.value)).await?);
            // Whoever made it can make another one.
            let maker = format!("person/{}", found.value.by);
            if let Some(Found { value: mut somebody, version }) = self.store.read::<Somebody>(maker.clone()).await? {
                somebody.made = None;
                last.push(changed(maker, version, &somebody));
            }
            if self.store.remove(others, last, held).await? {
                return Ok(());
            }
        }
    }

    pub async fn people(&self, me: &str, account: &str) -> Result<People, Refused> {
        self.enter(me, account, Role::Viewer).await?;
        let mut members = Vec::new();
        for (id, member) in self.store.list::<Membership>(&member_key(account, "")).await? {
            let Some(somebody) = self.store.read::<Somebody>(format!("person/{id}")).await? else { continue };
            let Membership { role, since } = member.value;
            members.push(Member { id, name: somebody.value.name, role, since, keys: Vec::new() });
        }
        members.sort_by_key(|member| member.since);
        let is_owner = members.iter().any(|member| member.id == me && member.role == Role::Owner);
        if is_owner {
            for (by, key) in self.keys_of(account).await? {
                if let Some(member) = members.iter_mut().find(|member| member.id == by) {
                    member.keys.push(key);
                }
            }
        }
        let invitations = if is_owner { self.store.list::<Invitee>(&invitation_key(account, "")).await? } else { Vec::new() };
        let mut invitations: Vec<_> = invitations.into_iter().map(|(id, invitee)| shown(id, invitee.value, None)).collect();
        invitations.sort_by(|a, b| (a.made, &a.who).cmp(&(b.made, &b.who)));
        Ok(People { members, invitations })
    }

    /// Changes what somebody may do. The keys of somebody who may no longer make any end.
    pub async fn set_role(&self, me: &str, account: &str, person: &str, role: Role) -> Result<(), Refused> {
        loop {
            let Found { value: mut entry, version } = self.enter_team(me, account).await?;
            let held = changed(account_key(account), version, &entry);
            let key = member_key(account, person);
            let member = self.store.read::<Membership>(key.clone()).await?;
            let member = member.ok_or_else(|| Refused::not_found(format!("they are not in {account}")))?;
            entry.owners = entry.owners + usize::from(role == Role::Owner) - usize::from(member.value.role == Role::Owner);
            has_owner(&entry, account)?;
            let becomes = Membership { role, ..member.value };
            let last = vec![changed(key, member.version, &becomes), changed(account_key(account), version, &entry)];
            let is_out = role < Role::Member;
            let keys = self.without_keys(account, |key| is_out && key.by == person).await?;
            if self.store.remove(keys, last, held).await? {
                return Ok(());
            }
        }
    }

    /// Takes somebody out of a team, and ends the keys they made. Everybody can take out themselves.
    pub async fn remove(&self, me: &str, account: &str, person: &str) -> Result<(), Refused> {
        loop {
            let needed = if me == person { Role::Viewer } else { Role::Owner };
            let Found { value: mut entry, version } = self.enter(me, account, needed).await?;
            let held = changed(account_key(account), version, &entry);
            let member = self.store.read::<Membership>(member_key(account, person)).await?;
            let member = member.ok_or_else(|| Refused::not_found(format!("they are not in {account}")))?;
            entry.people -= 1;
            entry.owners -= usize::from(member.value.role == Role::Owner);
            has_owner(&entry, account)?;
            let mut last =
                vec![removed(member_key(account, person), member.version), changed(account_key(account), version, &entry)];
            if let Some(is_in) = self.store.read::<In>(in_key(person, account)).await? {
                last.push(removed(in_key(person, account), is_in.version));
            }
            let keys = self.without_keys(account, |key| key.by == person).await?;
            if self.store.remove(keys, last, held).await? {
                return Ok(());
            }
        }
    }

    pub async fn invite(&self, me: &str, account: &str, invite: Invite) -> Result<Invitation, Refused> {
        let Invite { who, how, role } = invite;
        let who = who.trim().to_owned();
        if who.is_empty() || who.len() > 200 {
            return Err(Refused::invalid("an invitation needs the name or the address of somebody"));
        }
        if how != MAIL && !self.ways.contains_key(&how) {
            return Err(Refused::invalid(format!("this server has no way to sign in called {how}")));
        }
        loop {
            let Found { value: entry, version } = self.enter_team(me, account).await?;
            let secret = random()?;
            let id = hash(&secret);
            let link = self.page(&format!("/join/{account}/{secret}"));
            let invitee = Invitee { who: who.clone(), how: how.clone(), role, by: me.to_owned(), made: now() };
            let invitation = new(invitation_key(account, &id), &invitee, Some(invitee.made + INVITED_FOR));
            if self.store.write(vec![invitation, changed(account_key(account), version, &entry)]).await? {
                return Ok(shown(id, invitee, Some(link.into())));
            }
        }
    }

    pub async fn uninvite(&self, me: &str, account: &str, id: &str) -> Result<(), Refused> {
        self.enter_team(me, account).await?;
        let key = invitation_key(account, id);
        let invitation = self.store.read::<Invitee>(key.clone()).await?.ok_or_else(no_invitation)?;
        if self.store.write(vec![removed(key, invitation.version)]).await? { Ok(()) } else { Err(no_invitation()) }
    }

    pub async fn invited(&self, account: &str, secret: &str) -> Result<Invited, Refused> {
        let invitation = self.store.read::<Invitee>(invitation_key(account, &hash(secret))).await?.ok_or_else(no_invitation)?;
        let Invitee { who, how, role, by, .. } = invitation.value;
        let team = self.store.read::<Account>(account_key(account)).await?.ok_or_else(no_invitation)?;
        let by = self.store.read::<Somebody>(format!("person/{by}")).await?.ok_or_else(no_invitation)?;
        Ok(Invited { account: account.to_owned(), name: team.value.name, by: by.value.name, who, how, role })
    }

    pub async fn join(&self, me: &str, account: &str, secret: &str) -> Result<Mine, Refused> {
        let key = invitation_key(account, &hash(secret));
        loop {
            let invitation = self.store.read::<Invitee>(key.clone()).await?.ok_or_else(no_invitation)?;
            let Invitee { who, how, role, .. } = invitation.value;
            let somebody = self.somebody(me).await?.value;
            let is_meant = |known: &crate::accounts::Connected| known.way == how && known.name.eq_ignore_ascii_case(&who);
            if how != MAIL && !somebody.ways.iter().any(is_meant) {
                return Err(Refused::forbidden(format!("this invitation is for {who}. Sign in with {how} as {who}")));
            }
            let team = self.store.read::<Account>(account_key(account)).await?.ok_or_else(no_invitation)?;
            if self.store.read::<Membership>(member_key(account, me)).await?.is_some() {
                return Err(Refused::conflict(format!("you are in {account} already")));
            }
            let Found { value: mut entry, version } = team;
            entry.people += 1;
            entry.owners += usize::from(role == Role::Owner);
            let changes = vec![
                removed(key.clone(), invitation.version),
                new(member_key(account, me), &Membership { role, since: clock() }, None),
                new(in_key(me, account), &In {}, None),
                changed(account_key(account), version, &entry),
            ];
            if self.store.write(changes).await? {
                let (used, of) = self.minutes(account).await?;
                let (id, name, people) = (account.to_owned(), entry.name, entry.people);
                return Ok(Mine { id, name, own: false, role, people, used, of });
            }
        }
    }
}

/// An account with the one who made it in it.
fn begun(id: &str, account: &Account) -> Vec<Change> {
    vec![
        new(account_key(id), account, None),
        new(member_key(id, &account.by), &Membership { role: Role::Owner, since: clock() }, None),
        new(in_key(&account.by, id), &In {}, None),
    ]
}

fn has_owner(account: &Account, id: &str) -> Result<(), Refused> {
    if account.owners > 0 {
        return Ok(());
    }
    Err(Refused::conflict(format!("{id} needs an owner. Make somebody else one first")))
}

fn shown(id: String, invitee: Invitee, link: Option<String>) -> Invitation {
    let Invitee { who, how, role, made, .. } = invitee;
    Invitation { id, who, how, role, made: milliseconds(made), ends: milliseconds(made + INVITED_FOR), link }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_a_good_name_of_any() {
        assert_eq!(close_to("Ada Lovelace"), "ada-lovelace");
        assert_eq!(close_to("--grace__h--"), "grace-h");
        assert_eq!(close_to("李雷"), "somebody");
        for name in ["Ada", "a".repeat(100).as_str(), &format!("{} b", "a".repeat(32)), "***"] {
            assert!(is_good(&close_to(name)), "{name}");
            assert!(is_good(&format!("{}-10000", close_to(name))), "{name}");
        }
        for name in ["", "-", "-a", "a-", "A", "a/b", "v1", "sign-in", "a b", "ä"] {
            assert!(!is_good(name), "{name}");
        }
    }
}
