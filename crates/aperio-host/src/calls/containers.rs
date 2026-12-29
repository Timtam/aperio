//! Calendars, task lists, address books and sections themselves: what you do with them, not
//! what they hold.

use cal_core::outcome::Outcome;
use cal_core::question::{Said, Step};
use cal_core::{ColorLabelId, Section};
use host_core::container_actions::{
    ContainerActions, ContainerAt, ContainerMade, NewContainer, SectionSaved, SectionToSave,
};

use crate::call::host_calls;
use crate::{Host, HostError};

host_calls! { ContainerCalls, host;
    /// Create a calendar or an address book on this device, or a task list at an account.
    Send create_container(new: NewContainer) -> ContainerMade =
        Ok::<_, HostError>(host.container_actions().create(new).await);
    /// Call it `name`. One whose provider takes no name is called so on this device; an
    /// empty name gives it back the one it has there.
    Send rename_container(container: ContainerAt, name: String) -> Outcome =
        Ok::<_, HostError>(host.container_actions().rename(container, &name).await);
    /// Give it the colour of a label, or take it away.
    Write colour_container(container: ContainerAt, colour: Option<ColorLabelId>) -> Outcome =
        Ok::<_, HostError>(host.container_actions().colour(&container, colour));
    /// Put the task list `id` of this device, called `name`, below another one, or on the
    /// top level.
    Send move_task_list(id: String, name: String, below: Option<String>) -> Outcome =
        Ok::<_, HostError>(host.container_actions().move_list(&id, &name, below.as_deref()));
    /// Delete it with all it holds.
    Send delete_container(container: ContainerAt, said: Said) -> Step<Outcome> =
        Ok::<_, HostError>(host.container_actions().remove(&container, &said).await);

    /// Create a section, or give one another name and colour.
    Send save_section(section: SectionToSave) -> SectionSaved =
        Ok::<_, HostError>(host.container_actions().save_section(section).await);
    /// Delete a section. Its tasks stay, except where its provider deletes them too.
    Send delete_section(section: Section, said: Said) -> Step<Outcome> =
        Ok::<_, HostError>(host.container_actions().remove_section(&section, &said).await);
}

impl Host {
    fn container_actions(&self) -> ContainerActions<'_> {
        ContainerActions(self.containers())
    }
}
