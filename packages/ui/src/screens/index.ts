/*
 * Whole screens, composed from the kit's parts, @althar/ui/screens: the first run,
 * the launch and what shows if opening fails an update couldn't move the data or the profile is open elsewhere, the home you come back to, a new project, a
 * project's rules and repositories, its automations, each on its own page, and its artifacts, and Althar's own
 * page after an update, What's new and Coming next. They are one
 * product's compositions, kept apart from the parts so the parts' surface
 * stays general.
 */

export * from './AccountDoor/AccountDoor'
export * from './AccountDoor/CloudAccountPanel'
export * from './AccountDoor/CloudBenefits'
export * from './AccountDoor/SignInCode'
export * from './YourAccount/yourAccountText'
export * from './YourAccount/PersonPicture'
export * from './YourAccount/PictureEdit'
export * from './YourAccount/KeptField'
export * from './YourAccount/ProfileHead'
export * from './YourAccount/SignInWays'
export * from './YourAccount/SignedInPlaces'
export * from './YourAccount/DeleteAccount'
export * from './YourAccount/AccountCard'
export * from './YourAccount/SignInHero'
export * from './Welcome/Welcome'
export * from './Launch/Launch'
export * from './OpenFailed/OpenFailed'
export * from './DataNotMoved/DataNotMoved'
export * from './ProfileInUse/ProfileInUse'
export * from './ApiVersionMismatch/ApiVersionMismatch'
export * from './Home/ChatBar'
export * from './Home/Home'
export * from './NewProject/NewProject'
export * from './WorkspaceWelcome/WorkspaceWelcome'
export * from './ProjectRules/ProjectRules'
export * from './ProjectRepositories/ProjectRepositories'
export * from './Automations/Automations'
export * from './Automations/AutomationPage'
export * from './WhatsNew/WhatsNew'
export * from './WhatsNew/notes'
export * from './WhatsNew/YourWorkers'
export * from './WhatsNew/FeatureArt'
export * from './WhatsNew/Releases'
export * from './ComingNext/ComingNext'
export * from './ComingNext/RoadmapPicture'
export * from './Artifacts/Artifacts'
